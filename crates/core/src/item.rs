use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use crate::{Error, ErrorCode, Library, db};

#[derive(Debug, Serialize)]
pub struct ItemInfo {
    pub id: String,
    pub name: String,
    pub original_name: Option<String>,
    pub note: String,
    pub favorite: bool,
    pub media_type: Option<String>,
    pub byte_size: Option<i64>,
    pub state: String,
    pub own_path: Option<String>,
    pub external_path: Option<String>,
    pub fingerprint: Option<String>,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
}

impl Library {
    #[cfg(not(windows))]
    pub fn rename(&self, _id: &str, _new_name: &str) -> Result<ItemInfo, Error> {
        Err(Error::new(
            ErrorCode::UnsupportedPlatform,
            "File rename requires Windows",
        ))
    }

    pub fn item_info(&self, id: &str) -> Result<ItemInfo, Error> {
        let mut connection = db::read(&self.root)?;
        let transaction = connection.transaction()?;
        if db::validate(&transaction, &self.id, db::MIGRATIONS)? != db::SCHEMA_VERSION {
            return Err(Error::new(
                ErrorCode::UnsupportedSchema,
                "Open the library for migration before reading items",
            ));
        }
        let pending: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM pending_file_operation)",
            [],
            |row| row.get(0),
        )?;
        if pending {
            return Err(Error::new(
                ErrorCode::FileOperationPending,
                "Open the library for writing to reconcile an unfinished file operation",
            ));
        }
        read(&transaction, id)
    }
}

pub(crate) fn read(connection: &Connection, id: &str) -> Result<ItemInfo, Error> {
    let mut item = connection
        .query_row(
            "SELECT id, name, original_name, note, favorite, media_type, byte_size, state,
                own_path, external_path, fingerprint FROM cards WHERE id=?1",
            [id],
            |row| {
                Ok(ItemInfo {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    original_name: row.get(2)?,
                    note: row.get(3)?,
                    favorite: row.get(4)?,
                    media_type: row.get(5)?,
                    byte_size: row.get(6)?,
                    state: row.get(7)?,
                    own_path: row.get(8)?,
                    external_path: row.get(9)?,
                    fingerprint: row.get(10)?,
                    tags: Vec::new(),
                    collections: Vec::new(),
                })
            },
        )
        .optional()?
        .ok_or_else(|| Error::new(ErrorCode::ItemNotFound, "Item was not found"))?;
    let links = |sql| -> Result<Vec<String>, Error> {
        let mut statement = connection.prepare(sql)?;
        let values = statement
            .query_map([id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(values)
    };
    item.tags = links("SELECT tag_id FROM card_tags WHERE card_id=?1 ORDER BY tag_id")?;
    item.collections = links(
        "SELECT collection_id FROM collection_cards WHERE card_id=?1 ORDER BY collection_id",
    )?;
    Ok(item)
}
