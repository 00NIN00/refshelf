use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, Library, db, item};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NamedEntity {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AssignmentPatch {
    pub add_tags: Vec<String>,
    pub remove_tags: Vec<String>,
    pub add_collections: Vec<String>,
    pub remove_collections: Vec<String>,
}

pub(crate) fn ready(connection: &Connection, library: &Library) -> Result<(), Error> {
    if db::validate(connection, &library.id, db::MIGRATIONS)? != db::SCHEMA_VERSION {
        return Err(Error::new(
            ErrorCode::UnsupportedSchema,
            "Open the library for migration first",
        ));
    }
    let pending: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM pending_file_operation)",
        [],
        |row| row.get(0),
    )?;
    if pending {
        return Err(Error::new(
            ErrorCode::FileOperationPending,
            "Open the library for writing to reconcile its unfinished file operation",
        ));
    }
    Ok(())
}

impl Library {
    pub(crate) fn catalog_read<T>(
        &self,
        action: impl FnOnce(&Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut connection = db::read(&self.root)?;
        let tx = connection.transaction()?;
        ready(&tx, self)?;
        action(&tx)
    }

    pub(crate) fn catalog_write<T>(
        &self,
        action: impl FnOnce(&Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if !self.writable {
            return Err(Error::new(
                ErrorCode::AccessDenied,
                "The library was opened read-only",
            ));
        }
        // Share the P03 lock so removing an assignment cannot race a recorded file intent.
        #[cfg(windows)]
        let _guard = crate::operations::lock(self)?;
        let mut connection = db::write(&self.root, &self.id)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        ready(&tx, self)?;
        let before = tx.total_changes();
        let value = action(&tx)?;
        if tx.total_changes() != before {
            tx.execute(
                "UPDATE library SET revision=revision+1 WHERE singleton=1",
                [],
            )?;
        }
        tx.commit()?;
        Ok(value)
    }

    pub fn edit_item(
        &self,
        id: &str,
        note: Option<&str>,
        favorite: Option<bool>,
    ) -> Result<crate::ItemInfo, Error> {
        self.catalog_write(|tx| {
            item::read(tx, id)?;
            if note.is_some_and(|text| text.contains('\0')) {
                return Err(Error::new(ErrorCode::InvalidName, "Note cannot contain NUL"));
            }
            tx.execute("UPDATE cards SET note=coalesce(?2,note), favorite=coalesce(?3,favorite), modified_at=CURRENT_TIMESTAMP WHERE id=?1", params![id,note,favorite])?;
            item::read(tx,id)
        })
    }

    pub fn update_assignments(
        &self,
        ids: &[String],
        patch: &AssignmentPatch,
    ) -> Result<usize, Error> {
        if ids.is_empty() {
            return Err(Error::new(
                ErrorCode::InvalidAssignment,
                "Select at least one item",
            ));
        }
        for (add, remove) in [
            (&patch.add_tags, &patch.remove_tags),
            (&patch.add_collections, &patch.remove_collections),
        ] {
            if add.iter().any(|id| remove.contains(id)) {
                return Err(Error::new(
                    ErrorCode::InvalidAssignment,
                    "Cannot add and remove the same assignment",
                ));
            }
        }
        self.catalog_write(|tx| {
            require_assignments(tx, &patch.add_tags, &patch.add_collections)?;
            require_assignments(tx, &patch.remove_tags, &patch.remove_collections)?;
            for id in ids {
                item::read(tx, id)?;
            }
            let before = tx.total_changes();
            for id in ids {
                for tag in &patch.add_tags {
                    tx.execute(
                        "INSERT INTO card_tags VALUES(?1,?2) ON CONFLICT DO NOTHING",
                        params![id, tag],
                    )?;
                }
                for tag in &patch.remove_tags {
                    tx.execute(
                        "DELETE FROM card_tags WHERE card_id=?1 AND tag_id=?2",
                        params![id, tag],
                    )?;
                }
                for collection in &patch.add_collections {
                    tx.execute(
                        "INSERT INTO collection_cards VALUES(?1,?2) ON CONFLICT DO NOTHING",
                        params![collection, id],
                    )?;
                }
                for collection in &patch.remove_collections {
                    tx.execute(
                        "DELETE FROM collection_cards WHERE collection_id=?1 AND card_id=?2",
                        params![collection, id],
                    )?;
                }
            }
            Ok((tx.total_changes() - before) as usize)
        })
    }
}

pub(crate) fn require_assignments(
    connection: &Connection,
    tags: &[String],
    collections: &[String],
) -> Result<(), Error> {
    for (table, ids) in [("tags", tags), ("manual_collections", collections)] {
        for id in ids {
            require_entity(connection, table, id)?;
        }
    }
    Ok(())
}

pub(crate) fn require_entity(connection: &Connection, table: &str, id: &str) -> Result<(), Error> {
    let exists: bool = connection.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?1)"),
        [id],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(Error::new(
            ErrorCode::InvalidAssignment,
            format!("Unknown {table} ID: {id}"),
        ));
    }
    Ok(())
}

pub(crate) fn name(value: &str) -> Result<String, Error> {
    use unicode_normalization::UnicodeNormalization;
    let value: String = value.nfkc().collect();
    let value = value.trim().to_owned();
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(Error::new(
            ErrorCode::InvalidName,
            "Name must contain text and no control characters",
        ));
    }
    Ok(value)
}

pub(crate) fn new_id(connection: &Connection) -> Result<String, Error> {
    Ok(connection.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?)
}

pub(crate) fn list(connection: &Connection, table: &str) -> Result<Vec<NamedEntity>, Error> {
    Ok(connection
        .prepare(&format!("SELECT id,name FROM {table} ORDER BY id"))?
        .query_map([], |row| {
            Ok(NamedEntity {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

pub(crate) fn entity(connection: &Connection, table: &str, id: &str) -> Result<NamedEntity, Error> {
    connection
        .query_row(
            &format!("SELECT id,name FROM {table} WHERE id=?1"),
            [id],
            |row| {
                Ok(NamedEntity {
                    id: row.get(0)?,
                    name: row.get(1)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidAssignment,
                format!("Unknown {table} ID: {id}"),
            )
        })
}
