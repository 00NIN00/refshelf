use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use crate::{Error, ErrorCode, Library};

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
    pub state_reason: Option<String>,
    pub own_path: Option<String>,
    pub external_path: Option<String>,
    pub alternate_paths: Vec<String>,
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
        self.catalog_read(|tx| read(tx, id))
    }
}

pub(crate) fn read(connection: &Connection, id: &str) -> Result<ItemInfo, Error> {
    let mut item = connection
        .query_row(
            "SELECT id, name, original_name, note, favorite, media_type, byte_size, state,
                own_path, external_path, fingerprint, state_reason FROM cards WHERE id=?1",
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
                    alternate_paths: Vec::new(),
                    fingerprint: row.get(10)?,
                    state_reason: row.get(11)?,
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
    if item.own_path.is_none() {
        let mut statement = connection.prepare("SELECT DISTINCT f.path FROM source_files f JOIN sources s ON s.id=f.source_id WHERE f.card_id=?1 AND s.enabled=1 AND f.availability='available' AND f.path!=coalesce(?2,'') ORDER BY f.path")?;
        item.alternate_paths = statement
            .query_map(rusqlite::params![id, item.external_path], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
    }
    item.tags = links("SELECT tag_id FROM card_tags WHERE card_id=?1 ORDER BY tag_id")?;
    item.collections = links(
        "SELECT collection_id FROM collection_cards WHERE card_id=?1 ORDER BY collection_id",
    )?;
    Ok(item)
}
