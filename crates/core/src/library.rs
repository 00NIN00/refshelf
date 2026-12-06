use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, ErrorCode, db};

pub const API_VERSION: u32 = 1;
pub const FORMAT_VERSION: u32 = 1;
const MANIFEST: &str = "library.json";

#[derive(Debug)]
pub struct Library {
    root: PathBuf,
    id: String,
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
        if let Err(error) = fs::create_dir(path)
            && error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        let root = root(path)?;
        if fs::read_dir(&root)?.next().transpose()?.is_some() {
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                "Library folder must be empty",
            ));
        }

        // Exclusive creation lets only one initializer proceed after the empty-folder check.
        let staging = root.join("staging");
        fs::create_dir(&staging)?;
        let database = tempfile::NamedTempFile::new_in(&staging)?;
        let id = db::init(database.path())?;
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

        // Publish the manifest last so an incomplete initialization cannot look like a library.
        metadata
            .persist_noclobber(root.join(MANIFEST))
            .map_err(|error| error.error)?;
        Ok(Self { root, id })
    }

    pub fn open(path: &Path) -> Result<Self, Error> {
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
        let manifest: Manifest = serde_json::from_reader(BufReader::new(File::open(path)?))
            .map_err(|error| {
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
        let day = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| Error::new(ErrorCode::Storage, error.to_string()))?
            .as_secs()
            / 86_400;
        db::prepare(&root, &id, db::MIGRATIONS, day)?;
        Ok(Self { root, id })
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
