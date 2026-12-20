use crate::{Error, Library};
use rusqlite::params;
use serde::Serialize;
use std::{fs, io, path::Path};

#[derive(Debug, Serialize)]
pub struct CleanupResult {
    pub id: String,
    pub archived: bool,
    pub reason: String,
}

// A missing leaf is only evidence when the source and every containing directory
// can currently be opened. Unreadable/reparse directories fail closed.
fn verified_missing(root: &Path, path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if !parent.starts_with(root) {
        return false;
    }
    #[cfg(windows)]
    let Ok(_directories) = crate::identity::directories(parent) else {
        return false;
    };
    let Ok(root_real) = fs::canonicalize(root) else {
        return false;
    };
    if root_real != root || fs::read_dir(root).is_err() {
        return false;
    }
    let Ok(relative) = parent.strip_prefix(root) else {
        return false;
    };
    let mut directory = root.to_path_buf();
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return false;
        }
        directory.push(component.as_os_str());
        let Ok(metadata) = fs::symlink_metadata(&directory) else {
            return false;
        };
        #[cfg(windows)]
        let reparse = {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let reparse = metadata.file_type().is_symlink();
        if reparse || !metadata.is_dir() || fs::read_dir(&directory).is_err() {
            return false;
        }
    }
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

impl Library {
    pub fn cleanup_missing(&self, ids: &[String]) -> Result<Vec<CleanupResult>, Error> {
        self.catalog_write(|tx| {
            let mut results = Vec::new();
            for id in ids {
                let mut statement = tx.prepare("SELECT s.path,f.path,f.availability FROM source_files f JOIN sources s ON s.id=f.source_id WHERE f.card_id=?1 AND s.enabled=1")?;
                let paths = statement.query_map([id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<Result<Vec<_>,_>>()?;
                drop(statement);
                let eligible = !paths.is_empty() && paths.iter().all(|(root,path,state)| state == "missing" && verified_missing(Path::new(root), Path::new(path)));
                let changed = if eligible { tx.execute("UPDATE cards SET state='archived',state_reason='cleanup',archived_fingerprint=fingerprint WHERE id=?1 AND own_path IS NULL AND state='missing'", params![id])? } else { 0 };
                results.push(CleanupResult { id:id.clone(), archived:changed == 1, reason:if changed == 1 { "archived" } else { "not_currently_verified_missing" }.into() });
            }
            Ok(results)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    #[test]
    fn cleanup_rechecks_root_and_leaf_and_preserves_metadata() {
        let area = tempfile::tempdir().unwrap();
        let lib = Library::init(&area.path().join("library")).unwrap();
        let source = area.path().join("source");
        fs::create_dir(&source).unwrap();
        let source = lib.add_source(&source).unwrap();
        let root = Path::new(&source.path);
        let file = root.join("file.gif");
        let db = Connection::open(area.path().join("library/catalog.sqlite")).unwrap();
        db.execute("INSERT INTO cards(id,name,state,note,favorite,external_path,fingerprint) VALUES('c','file.gif','missing','keep',1,?1,'fingerprint')", [file.to_str().unwrap()]).unwrap();
        db.execute("INSERT INTO source_files(source_id,path,card_id,availability) VALUES(?1,?2,'c','missing')", params![source.id,file.to_str().unwrap()]).unwrap();
        drop(db);
        fs::write(&file, b"restored").unwrap();
        assert!(!lib.cleanup_missing(&["c".into()]).unwrap()[0].archived);
        fs::remove_file(&file).unwrap();
        let offline = area.path().join("offline");
        fs::rename(root, &offline).unwrap();
        assert!(!lib.cleanup_missing(&["c".into()]).unwrap()[0].archived);
        fs::rename(&offline, root).unwrap();
        assert!(lib.cleanup_missing(&["c".into()]).unwrap()[0].archived);
        let item = lib.item_info("c").unwrap();
        assert_eq!(item.state, "archived");
        assert_eq!(item.note, "keep");
        assert!(item.favorite);
    }
}
