use caseless::Caseless;
use rusqlite::{Connection, OptionalExtension, params};
use unicode_normalization::UnicodeNormalization;

use crate::{Error, ErrorCode, Library, NamedEntity, catalog, collections};

pub(crate) fn fold(value: &str) -> String {
    value.nfkc().default_case_fold().nfkc().collect()
}

pub(crate) fn normalize_legacy(connection: &Connection) -> Result<(), Error> {
    let tags = catalog::list(connection, "tags")?;
    let mut keys = std::collections::HashMap::new();
    for tag in &tags {
        let key = fold(&catalog::name(&tag.name)?);
        if let Some(previous) = keys.insert(key, tag) {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "Legacy tags {} ({}) and {} ({}) have equivalent Unicode names. Catalog unchanged; preserve the snapshot and resolve this conflict explicitly before migration.",
                    previous.name, previous.id, tag.name, tag.id
                ),
            ));
        }
    }
    // Free every old key first; IDs and card links stay intact.
    connection.execute("UPDATE tags SET normalized_name=char(0)||id", [])?;
    for tag in tags {
        let name = catalog::name(&tag.name)?;
        connection.execute(
            "UPDATE tags SET name=?2,normalized_name=?3 WHERE id=?1",
            params![tag.id, name, fold(&name)],
        )?;
    }
    Ok(())
}

impl Library {
    pub fn tags(&self) -> Result<Vec<NamedEntity>, Error> {
        self.catalog_read(|tx| catalog::list(tx, "tags"))
    }

    pub fn create_tag(&self, value: &str) -> Result<NamedEntity, Error> {
        let name = catalog::name(value)?;
        self.catalog_write(|tx| {
            let key = fold(&name);
            let existing: Option<String> = tx
                .query_row(
                    "SELECT id FROM tags WHERE normalized_name=?1",
                    [&key],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                return catalog::entity(tx, "tags", &id);
            }
            let id = catalog::new_id(tx)?;
            tx.execute("INSERT INTO tags VALUES(?1,?2,?3)", params![id, name, key])?;
            Ok(NamedEntity { id, name })
        })
    }

    pub fn rename_tag(&self, id: &str, value: &str) -> Result<NamedEntity, Error> {
        let name = catalog::name(value)?;
        self.catalog_write(|tx| {
            catalog::require_entity(tx, "tags", id)?;
            let key = fold(&name);
            let collision: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM tags WHERE normalized_name=?1 AND id!=?2)",
                params![key, id],
                |row| row.get(0),
            )?;
            if collision {
                return Err(Error::new(
                    ErrorCode::Conflict,
                    "A tag with this normalized name already exists",
                ));
            }
            tx.execute(
                "UPDATE tags SET name=?2, normalized_name=?3 WHERE id=?1",
                params![id, name, key],
            )?;
            catalog::entity(tx, "tags", id)
        })
    }

    pub fn delete_tag(&self, id: &str) -> Result<(), Error> {
        self.catalog_write(|tx| {
            catalog::require_entity(tx, "tags", id)?;
            collections::require_no_dependents(tx, id, true)?;
            tx.execute("DELETE FROM tags WHERE id=?1", [id])?;
            Ok(())
        })
    }
}
