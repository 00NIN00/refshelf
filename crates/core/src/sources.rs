use crate::{Error, ErrorCode, Library, catalog};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Serialize)]
pub struct Source {
    pub id: String,
    pub path: String,
    pub enabled: bool,
    pub generation: i64,
    pub availability: String,
}

pub(crate) fn regular_directory_chain(path: &Path) -> Result<PathBuf, Error> {
    let absolute = std::path::absolute(path)?;
    if absolute
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(Error::new(
            ErrorCode::InvalidDestination,
            "Source path cannot contain parent components",
        ));
    }
    let mut current = PathBuf::new();
    for component in absolute.components() {
        current.push(component.as_os_str());
        if matches!(component, Component::Prefix(_) | Component::RootDir) {
            continue;
        }
        let metadata = fs::symlink_metadata(&current)?;
        #[cfg(windows)]
        let reparse = {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let reparse = metadata.file_type().is_symlink();
        if reparse || !metadata.is_dir() {
            return Err(Error::new(
                ErrorCode::InvalidDestination,
                format!(
                    "Source component must be a regular directory: {}",
                    current.display()
                ),
            ));
        }
    }
    Ok(fs::canonicalize(absolute)?)
}

fn overlaps(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let a = a.to_string_lossy().to_lowercase();
        let b = b.to_string_lossy().to_lowercase();
        let a = Path::new(&a);
        let b = Path::new(&b);
        a.starts_with(b) || b.starts_with(a)
    }
    #[cfg(not(windows))]
    {
        a.starts_with(b) || b.starts_with(a)
    }
}

impl Library {
    pub fn add_source(&self, path: &Path) -> Result<Source, Error> {
        #[cfg(any(windows, target_os = "linux"))]
        let _directories = crate::identity::directories(&std::path::absolute(path)?)?;
        let path = regular_directory_chain(path)?;
        #[cfg(any(windows, target_os = "linux"))]
        crate::operations::require_windows_disk(&path)?;
        if overlaps(&path, &self.root) {
            return Err(Error::new(
                ErrorCode::InvalidDestination,
                "Source and library cannot overlap",
            ));
        }
        let path = path
            .to_str()
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::InvalidDestination,
                    "Source path must be valid Unicode",
                )
            })?
            .to_owned();
        self.catalog_write(|tx| {
            let lookup = if cfg!(windows) { "SELECT id,enabled,generation,availability FROM sources WHERE path=?1 COLLATE NOCASE" } else { "SELECT id,enabled,generation,availability FROM sources WHERE path=?1" };
            let existing: Option<(String, bool, i64, String)> = tx
                .query_row(
                    lookup,
                    [&path],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if let Some((id, enabled, generation, availability)) = existing {
                if !enabled {
                    tx.execute(
                        "UPDATE sources SET enabled=1,generation=generation+1,availability='unverified' WHERE id=?1",
                        [&id],
                    )?;
                }
                return Ok(Source {
                    id,
                    path: path.clone(),
                    enabled: true,
                    generation: generation + i64::from(!enabled),
                    availability: if enabled { availability } else { "unverified".into() },
                });
            }
            let id = catalog::new_id(tx)?;
            tx.execute(
                "INSERT INTO sources(id,path) VALUES(?1,?2)",
                params![id, path],
            )?;
            Ok(Source {
                id,
                path: path.clone(),
                enabled: true,
                generation: 1,
                availability: "unverified".into(),
            })
        })
    }

    pub fn sources(&self) -> Result<Vec<Source>, Error> {
        self.catalog_read(|tx| {
            Ok(tx
                .prepare(
                    "SELECT id,path,enabled,generation,availability FROM sources WHERE enabled=1 ORDER BY id",
                )?
                .query_map([], |r| {
                    Ok(Source {
                        id: r.get(0)?,
                        path: r.get(1)?,
                        enabled: r.get(2)?,
                        generation: r.get(3)?,
                        availability: r.get(4)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?)
        })
    }

    pub fn remove_source(&self, id: &str) -> Result<(), Error> {
        self.catalog_write(|tx| {
            let changed = tx.execute("UPDATE sources SET enabled=0,generation=generation+1 WHERE id=?1 AND enabled=1", [id])?;
            if changed == 0 { return Err(Error::new(ErrorCode::InvalidAssignment, "Unknown enabled source")); }
            tx.execute("UPDATE cards SET state='archived', state_reason='source_removed', archived_fingerprint=fingerprint WHERE own_path IS NULL AND state!='archived' AND id IN (SELECT card_id FROM source_files WHERE source_id=?1) AND NOT EXISTS (SELECT 1 FROM source_files f JOIN sources s ON s.id=f.source_id WHERE f.card_id=cards.id AND s.enabled=1)", [id])?;
            tx.execute("UPDATE cards SET state='source_unavailable', state_reason='source_removed' WHERE own_path IS NULL AND state!='archived' AND external_path IN (SELECT path FROM source_files WHERE source_id=?1) AND NOT EXISTS (SELECT 1 FROM source_files f JOIN sources s ON s.id=f.source_id WHERE f.card_id=cards.id AND f.path=cards.external_path AND s.enabled=1)", [id])?;
            #[cfg(any(windows, target_os = "linux"))]
            crate::sync::windows::switch_available(tx)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn add_remove_and_readd_preserves_source_id_and_files() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(&area.path().join("library")).unwrap();
        let source = area.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("file.gif"), b"fixture").unwrap();
        let first = library.add_source(&source).unwrap();
        assert_eq!(library.sources().unwrap().len(), 1);
        library.remove_source(&first.id).unwrap();
        assert!(library.sources().unwrap().is_empty());
        assert_eq!(fs::read(source.join("file.gif")).unwrap(), b"fixture");
        let again = library.add_source(&source).unwrap();
        assert_eq!(again.id, first.id);
        assert!(again.generation > first.generation);
        assert_eq!(
            Library::open(&area.path().join("library"))
                .unwrap()
                .sources()
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn source_cannot_overlap_library() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("library");
        let library = Library::init(&root).unwrap();
        for path in [area.path(), root.as_path(), root.join("media").as_path()] {
            assert_eq!(
                library.add_source(path).unwrap_err().code(),
                ErrorCode::InvalidDestination
            );
        }
    }
}
