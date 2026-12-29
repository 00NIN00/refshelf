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

/// Catalog fields required to resolve an item's preview. This is only metadata;
/// callers must still validate availability, paths, and media before use.
#[derive(Debug)]
pub struct ItemPreviewInfo {
    pub state: String,
    pub media_type: Option<String>,
    pub own_path: Option<String>,
    pub external_path: Option<String>,
    pub byte_size: Option<i64>,
}

impl Library {
    #[cfg(not(any(windows, target_os = "linux")))]
    pub fn rename(&self, _id: &str, _new_name: &str) -> Result<ItemInfo, Error> {
        Err(Error::new(
            ErrorCode::UnsupportedPlatform,
            "Physical file rename is disabled in this platform preview until safe race-resistant moves are verified",
        ))
    }

    pub fn item_info(&self, id: &str) -> Result<ItemInfo, Error> {
        self.catalog_read(|tx| read(tx, id))
    }

    pub fn item_preview_info(&self, id: &str) -> Result<ItemPreviewInfo, Error> {
        self.catalog_read(|tx| {
            tx.query_row(
                "SELECT state, media_type, own_path, external_path, byte_size FROM cards WHERE id=?1",
                [id],
                |row| {
                    Ok(ItemPreviewInfo {
                        state: row.get(0)?,
                        media_type: row.get(1)?,
                        own_path: row.get(2)?,
                        external_path: row.get(3)?,
                        byte_size: row.get(4)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| Error::new(ErrorCode::ItemNotFound, "Item was not found"))
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_projection_matches_existing_item_fields_without_writes() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(area.path()).unwrap();
        let db = Connection::open(area.path().join("catalog.sqlite")).unwrap();
        db.execute_batch(
            "INSERT INTO tags VALUES ('fixture-tag','Fixture','fixture');
             INSERT INTO manual_collections VALUES ('fixture-collection','Fixture');
             INSERT INTO cards(id,name,note,favorite,media_type,state,own_path,byte_size) VALUES
                ('owned','Owned','Note not needed by preview',1,'jpeg','available','media/sample/demo.jpg',123);
             INSERT INTO cards(id,name,media_type,state,external_path,byte_size) VALUES
                ('external','External','gif','available','external/demo.gif',456),
                ('offline','Offline',NULL,'source_unavailable','external/missing.gif',NULL);
             INSERT INTO card_tags VALUES ('owned','fixture-tag');
             INSERT INTO collection_cards VALUES ('fixture-collection','external');",
        )
        .unwrap();
        drop(db);
        let revision = library.info().unwrap().catalog_revision;
        for id in ["owned", "external", "offline"] {
            let full = library.item_info(id).unwrap();
            let projected = library.item_preview_info(id).unwrap();
            assert_eq!(projected.state, full.state);
            assert_eq!(projected.media_type, full.media_type);
            assert_eq!(projected.own_path, full.own_path);
            assert_eq!(projected.external_path, full.external_path);
            assert_eq!(projected.byte_size, full.byte_size);
        }
        let missing = library.item_preview_info("not-an-item").unwrap_err();
        let original = library.item_info("not-an-item").unwrap_err();
        assert_eq!(missing.code(), original.code());
        assert_eq!(missing.to_string(), original.to_string());
        assert_eq!(library.info().unwrap().catalog_revision, revision);
    }
}
