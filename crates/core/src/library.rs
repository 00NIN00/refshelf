use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, ErrorCode, db};

#[cfg(windows)]
#[path = "recovery.rs"]
pub(crate) mod recovery;
#[cfg(target_os = "linux")]
#[path = "recovery-linux.rs"]
pub(crate) mod recovery;

pub const API_VERSION: u32 = 1;
pub const FORMAT_VERSION: u32 = 1;
const MANIFEST: &str = "library.json";

#[derive(Debug)]
pub struct Library {
    pub(crate) root: PathBuf,
    pub(crate) id: String,
    pub(crate) writable: bool,
}

#[derive(Debug, Serialize)]
pub struct LibraryInfo {
    pub api_version: u32,
    pub library_id: String,
    pub format_version: u32,
    pub schema_version: i64,
    pub catalog_revision: i64,
    pub settings: Value,
}

#[derive(Deserialize, Serialize)]
struct Manifest {
    format_version: u32,
    library_id: String,
}

impl Library {
    pub fn init(path: &Path) -> Result<Self, Error> {
        Self::init_with_migrations(path, db::MIGRATIONS)
    }

    pub(crate) fn init_with_migrations(path: &Path, migrations: &[&str]) -> Result<Self, Error> {
        let (library, manifest) = Self::prepare_init(path, migrations)?;
        library.publish_manifest(manifest)
    }

    fn prepare_init(
        path: &Path,
        migrations: &[&str],
    ) -> Result<(Self, tempfile::NamedTempFile), Error> {
        if let Err(error) = fs::create_dir(path)
            && error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        let root = root(path)?;
        if fs::read_dir(&root)?.next().transpose()?.is_some() {
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                "Library folder must be empty. Keep the existing folder and retry in a new empty folder.",
            ));
        }

        // Exclusive creation lets only one initializer proceed after the empty-folder check.
        let staging = root.join("staging");
        fs::create_dir(&staging)?;
        let database = tempfile::NamedTempFile::new_in(&staging)?;
        let id = db::init(database.path(), migrations)?;
        database.as_file().sync_all()?;
        let mut metadata = tempfile::NamedTempFile::new_in(&staging)?;
        let manifest = Manifest {
            format_version: FORMAT_VERSION,
            library_id: id.clone(),
        };
        serde_json::to_writer(&mut metadata, &manifest).map_err(|error| {
            Error::new(
                ErrorCode::Storage,
                format!("Could not write library metadata: {error}"),
            )
        })?;
        metadata.as_file().sync_all()?;
        for name in ["media", "previews", "backups"] {
            fs::create_dir(root.join(name))?;
        }
        database
            .persist_noclobber(root.join(db::CATALOG))
            .map_err(|error| error.error)?;

        Ok((
            Self {
                root,
                id,
                writable: true,
            },
            metadata,
        ))
    }

    fn publish_manifest(self, manifest: tempfile::NamedTempFile) -> Result<Self, Error> {
        // Publish the manifest last so an incomplete initialization cannot look like a library.
        manifest.persist_noclobber(self.root.join(MANIFEST)).map_err(|error| {
            Error::new(
                ErrorCode::PartialInit,
                format!(
                    "Partially initialized library: could not publish library.json: {}. Keep the existing folder and retry in a new empty folder.",
                    error.error,
                ),
            )
        })?;
        Ok(self)
    }

    pub fn open(path: &Path) -> Result<Self, Error> {
        let mut library = Self::from_manifest(path)?;
        let day = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| Error::new(ErrorCode::Storage, error.to_string()))?
            .as_secs()
            / 86_400;
        library.writable = true;
        #[cfg(any(windows, target_os = "linux"))]
        crate::operations::recover_on_open(&library)?;
        db::prepare(&library.root, &library.id, db::MIGRATIONS, day)?;
        #[cfg(any(windows, target_os = "linux"))]
        crate::operations::recover_on_open(&library)?;
        Ok(library)
    }

    pub fn open_read_only(path: &Path) -> Result<Self, Error> {
        let library = Self::from_manifest(path)?;
        let mut connection = db::read(&library.root)?;
        let transaction = connection.transaction()?;
        db::validate(&transaction, &library.id, db::MIGRATIONS)?;
        Ok(library)
    }

    /// Roll back an interrupted transaction in a new copy of a closed Windows library.
    pub fn recover(source: &Path, destination: &Path) -> Result<LibraryInfo, Error> {
        #[cfg(windows)]
        return recovery::recover(source, destination);
        #[cfg(not(windows))]
        {
            let _ = (source, destination);
            Err(Error::new(
                ErrorCode::UnsupportedPlatform,
                "Recovery requires Windows",
            ))
        }
    }

    pub(crate) fn from_manifest(path: &Path) -> Result<Self, Error> {
        let root = root(path)?;
        let path = root.join(MANIFEST);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(Error::new(
                    ErrorCode::NotFound,
                    "Library manifest is missing",
                ));
            }
            Err(error) => return Err(error.into()),
            Ok(_) => {
                return Err(Error::new(
                    ErrorCode::InvalidCatalog,
                    "Library manifest must be a regular file",
                ));
            }
        }
        Self::from_manifest_reader(root, BufReader::new(File::open(path)?))
    }

    pub(crate) fn from_manifest_reader(
        root: PathBuf,
        reader: impl std::io::Read,
    ) -> Result<Self, Error> {
        let manifest: Manifest = serde_json::from_reader(reader).map_err(|error| {
            Error::new(
                ErrorCode::InvalidCatalog,
                format!("Invalid library manifest: {error}"),
            )
        })?;
        if manifest.format_version != FORMAT_VERSION {
            return Err(Error::new(
                ErrorCode::IncompatibleFormat,
                format!(
                    "Library format {} is unsupported (expected {FORMAT_VERSION})",
                    manifest.format_version
                ),
            ));
        }
        let id = manifest.library_id;
        if id.len() != 32
            || !id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(Error::new(ErrorCode::InvalidCatalog, "Invalid library ID"));
        }
        Ok(Self {
            root,
            id,
            writable: false,
        })
    }

    pub fn info(&self) -> Result<LibraryInfo, Error> {
        self.inspect(false)
    }

    pub fn check(&self) -> Result<LibraryInfo, Error> {
        self.inspect(true)
    }

    fn inspect(&self, check: bool) -> Result<LibraryInfo, Error> {
        let mut connection = db::read(&self.root)?;
        let transaction = connection.transaction()?;
        let schema_version = db::validate(&transaction, &self.id, db::MIGRATIONS)?;
        if check {
            db::check(&transaction)?;
        }
        let (catalog_revision, settings) = db::metadata(&transaction)?;
        let settings = serde_json::from_str(&settings).map_err(|error| {
            Error::new(
                ErrorCode::InvalidCatalog,
                format!("Invalid library settings: {error}"),
            )
        })?;
        if !matches!(&settings, Value::Object(_)) {
            return Err(Error::new(
                ErrorCode::InvalidCatalog,
                "Library settings must be an object",
            ));
        }
        Ok(LibraryInfo {
            api_version: API_VERSION,
            library_id: self.id.clone(),
            format_version: FORMAT_VERSION,
            schema_version,
            catalog_revision,
            settings,
        })
    }
}

fn root(path: &Path) -> Result<PathBuf, Error> {
    let root = fs::canonicalize(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
            Error::new(ErrorCode::NotFound, "Library folder does not exist")
        }
        _ => error.into(),
    })?;
    if !fs::metadata(&root)?.is_dir() {
        return Err(Error::new(
            ErrorCode::NotFound,
            "Library path must be a folder",
        ));
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_collision_preserves_data_and_reports_partial_init() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("first");
        let (library, manifest) = Library::prepare_init(&root, db::MIGRATIONS).unwrap();
        let external_manifest = root.join(MANIFEST);
        fs::write(&external_manifest, b"external data").unwrap();
        let catalog = root.join(db::CATALOG);
        let catalog_bytes = fs::read(&catalog).unwrap();

        let error = library.publish_manifest(manifest).unwrap_err();
        assert_eq!(error.code(), ErrorCode::PartialInit);
        assert!(error.to_string().contains("new empty folder"));
        assert_eq!(fs::read(&external_manifest).unwrap(), b"external data");
        assert_eq!(fs::read(&catalog).unwrap(), catalog_bytes);

        fs::remove_file(&external_manifest).unwrap();
        let blocked = Library::init(&root).unwrap_err();
        assert_eq!(blocked.code(), ErrorCode::AlreadyExists);
        assert!(blocked.to_string().contains("new empty folder"));
        Library::init(&area.path().join("second"))
            .unwrap()
            .check()
            .unwrap();
        assert_eq!(fs::read(&catalog).unwrap(), catalog_bytes);
    }
}
