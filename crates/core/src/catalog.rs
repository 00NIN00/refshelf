use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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

/// A compact metadata snapshot of an explicit, deduplicated item selection.
#[derive(Debug, Serialize)]
pub struct ItemMetadataSummary {
    pub total: usize,
    pub favorite_count: usize,
    pub note: ItemNoteSummary,
    pub catalog_revision: i64,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ItemNoteSummary {
    Common(String),
    Mixed,
}

#[derive(Clone, Copy, Debug)]
pub enum ItemMetadataEdit<'a> {
    Note(&'a str),
    Favorite(bool),
}

fn selected_item_ids(ids: &[String]) -> Result<Vec<&str>, Error> {
    if ids.is_empty()
        || ids
            .iter()
            .any(|id| id.is_empty() || id.len() > 128 || id.contains('\0'))
    {
        return Err(Error::new(
            ErrorCode::InvalidAssignment,
            "Select valid item IDs",
        ));
    }
    let mut seen = HashSet::new();
    Ok(ids
        .iter()
        .map(String::as_str)
        .filter(|id| seen.insert(*id))
        .collect())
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
        #[cfg(any(windows, target_os = "linux"))]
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

    pub fn summarize_item_metadata(&self, ids: &[String]) -> Result<ItemMetadataSummary, Error> {
        let ids = selected_item_ids(ids)?;
        self.catalog_read(|tx| {
            let (catalog_revision, _) = db::metadata(tx)?;
            let mut query = tx.prepare("SELECT favorite,note FROM cards WHERE id=?1")?;
            let mut favorite_count = 0;
            let mut common = None;
            let mut mixed = false;
            for id in &ids {
                let (favorite, note): (bool, String) = query
                    .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?
                    .ok_or_else(|| Error::new(ErrorCode::ItemNotFound, "Item was not found"))?;
                favorite_count += usize::from(favorite);
                if !mixed {
                    if let Some(first) = &common {
                        mixed = first != &note;
                        if mixed {
                            common = None;
                        }
                    } else {
                        common = Some(note);
                    }
                }
            }
            Ok(ItemMetadataSummary {
                total: ids.len(),
                favorite_count,
                note: common.map_or(ItemNoteSummary::Mixed, ItemNoteSummary::Common),
                catalog_revision,
            })
        })
    }

    /// Edit exactly the selected cards in one transaction. An optional revision
    /// prevents replacing metadata if the reviewed catalog snapshot has changed.
    pub fn edit_item_metadata(
        &self,
        ids: &[String],
        edit: ItemMetadataEdit<'_>,
        expected_revision: Option<i64>,
    ) -> Result<usize, Error> {
        let ids = selected_item_ids(ids)?;
        if matches!(edit, ItemMetadataEdit::Note(note) if note.contains('\0')) {
            return Err(Error::new(
                ErrorCode::InvalidName,
                "Note cannot contain NUL",
            ));
        }
        self.catalog_write(|tx| {
            if let Some(expected) = expected_revision
                && db::metadata(tx)?.0 != expected
            {
                return Err(Error::new(ErrorCode::StalePage, "Catalog changed; review the selected card metadata before editing"));
            }
            let mut exists = tx.prepare("SELECT 1 FROM cards WHERE id=?1")?;
            for id in &ids {
                if !exists.exists([id])? {
                    return Err(Error::new(ErrorCode::ItemNotFound, "Item was not found"));
                }
            }
            let (sql, value): (_, &dyn rusqlite::ToSql) = match &edit {
                ItemMetadataEdit::Note(note) => ("UPDATE cards SET note=?2, modified_at=CURRENT_TIMESTAMP WHERE id=?1 AND note<>?2", note),
                ItemMetadataEdit::Favorite(favorite) => ("UPDATE cards SET favorite=?2, modified_at=CURRENT_TIMESTAMP WHERE id=?1 AND favorite<>?2", favorite),
            };
            let mut update = tx.prepare(sql)?;
            let mut affected = 0;
            for id in ids {
                affected += update.execute(params![id, value])?;
            }
            Ok(affected)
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
