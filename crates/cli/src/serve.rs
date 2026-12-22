use refshelf_core::{
    AssignmentPatch, CatalogSort, Error, ImportInput, ImportProgress, ImportRequest,
    ItemMetadataEdit, Library, Page, PageDirection, QuerySpec, SearchResult, SmartCollection,
    SourceProgress, UpdateRequest, VideoValidation,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs,
    io::{self, BufRead, Read, Write},
    path::{Component, Path, PathBuf},
    process::ExitCode,
};

const VERSION: u32 = 1;
const MAX_FRAME: usize = 1024 * 1024;
const MAX_IMPORTS: usize = 512;

#[derive(Debug, Serialize)]
struct Failure {
    code: &'static str,
    message: String,
}

impl Failure {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::new(error.code().as_str(), error.to_string())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    method: String,
    #[serde(default = "empty_params")]
    params: Value,
}

fn empty_params() -> Value {
    json!({})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TagDelete {
    id: String,
    update_dependents: Option<Vec<SmartCollection>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdName {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ids {
    ids: Vec<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Edge {
    Last,
}

fn search_response(result: SearchResult, backwards: bool) -> Value {
    let mut value = json!(result);
    if backwards && value.get("previous_page").is_none() {
        value["previous_page"] = Value::Null;
    }
    value
}

fn backwards(edge: Option<Edge>, page: &Page) -> bool {
    edge.is_some()
        || page
            .cursor
            .as_ref()
            .is_some_and(|cursor| cursor.direction == PageDirection::Backward)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(default)]
    query: QuerySpec,
    #[serde(default)]
    page: Page,
    #[serde(default)]
    sort: CatalogSort,
    edge: Option<Edge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SmartSearch {
    id: String,
    #[serde(default)]
    page: Page,
    #[serde(default)]
    sort: CatalogSort,
    edge: Option<Edge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SmartCreate {
    name: String,
    query: QuerySpec,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SmartUpdate {
    id: String,
    name: String,
    query: QuerySpec,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemAssign {
    ids: Vec<String>,
    patch: AssignmentPatch,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemEdit {
    id: String,
    note: Option<String>,
    favorite: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum ItemEditMany {
    Note {
        ids: Vec<String>,
        note: String,
        expected_revision: Option<i64>,
    },
    Favorite {
        ids: Vec<String>,
        favorite: bool,
        expected_revision: Option<i64>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportSource {
    path: PathBuf,
    name: Option<String>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum DesktopVideoValidation {
    #[default]
    Quick,
    Full,
}

impl From<DesktopVideoValidation> for VideoValidation {
    fn from(mode: DesktopVideoValidation) -> Self {
        match mode {
            DesktopVideoValidation::Quick => Self::Quick,
            DesktopVideoValidation::Full => Self::Full,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Import {
    sources: Vec<ImportSource>,
    #[serde(default)]
    progress: bool,
    #[serde(default)]
    video_validation: DesktopVideoValidation,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    collections: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceAdd {
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceScan {
    id: Option<String>,
    #[serde(default)]
    progress: bool,
}

enum Progress {
    Import(ImportProgress),
    Source(SourceProgress),
}

fn parse<T: DeserializeOwned>(params: Value) -> Result<T, Failure> {
    serde_json::from_value(params)
        .map_err(|error| Failure::new("invalid_params", error.to_string()))
}

fn check_nonempty(ids: &[String]) -> Result<(), Failure> {
    if ids.is_empty() {
        return Err(Failure::new("invalid_params", "Select at least one item"));
    }
    Ok(())
}

fn unavailable() -> Failure {
    Failure::new("preview_unavailable", "Item has no available local preview")
}

fn reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

// Catalog-derived paths only; never accept an arbitrary path as a preview
// argument. Reject nonregular files, replaced path components and directory
// or file aliases. The main process must not expose the path as a file API.
fn plain_path(path: &Path) -> bool {
    let mut at = PathBuf::new();
    for component in path.components() {
        at.push(component.as_os_str());
        match component {
            Component::Prefix(_) | Component::RootDir => continue,
            Component::Normal(_) => (),
            _ => return false,
        }
        let Ok(metadata) = at.symlink_metadata() else {
            return false;
        };
        if reparse(&metadata) || (at != path && !metadata.is_dir()) {
            return false;
        }
    }
    true
}

fn preview(root: &Path, library: &Library, id: &str) -> Result<Value, Failure> {
    let card = library.item_preview_info(id)?;
    if card.state != "available" {
        return Err(unavailable());
    }
    let format = card.media_type.as_deref().ok_or_else(unavailable)?;
    let (path, own) = if let Some(owned) = card.own_path.as_deref() {
        let relative = Path::new(owned);
        if !relative.starts_with("media")
            || relative.components().count() < 2
            || !relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(unavailable());
        }
        (root.join(relative), true)
    } else if let Some(external) = card.external_path {
        (PathBuf::from(external), false)
    } else {
        return Err(unavailable());
    };
    if !path.is_absolute() || !plain_path(&path) {
        return Err(unavailable());
    }
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(unavailable)?;
    let kind = match (format, extension.as_str()) {
        // The catalog records the decoded image format, not a filename guess.
        // Keep the extension allowlist; Electron also checks the actual bytes
        // before sending the precisely typed response.
        ("jpeg" | "png" | "webp" | "gif", "jpg" | "jpeg" | "jfif" | "png" | "webp" | "gif") => {
            if format == "gif" {
                "gif"
            } else {
                "image"
            }
        }
        ("mp4", "mp4") | ("webm", "webm") => "video",
        _ => return Err(unavailable()),
    };
    let metadata = path.symlink_metadata().map_err(|_| unavailable())?;
    if !metadata.is_file()
        || reparse(&metadata)
        || card
            .byte_size
            .is_some_and(|size| u64::try_from(size).ok() != Some(metadata.len()))
    {
        return Err(unavailable());
    }
    let resolved = path.canonicalize().map_err(|_| unavailable())?;
    let in_root = |allowed: &Path| {
        plain_path(allowed)
            && allowed
                .canonicalize()
                .is_ok_and(|allowed| resolved != allowed && resolved.starts_with(allowed))
    };
    let allowed = if own {
        in_root(&root.join("media"))
    } else {
        library
            .sources()?
            .into_iter()
            .any(|source| source.enabled && in_root(Path::new(&source.path)))
    };
    if !allowed {
        return Err(unavailable());
    }
    Ok(json!({"path":resolved,"media_type":kind,"format":format}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipboardCopy {
    ids: Vec<String>,
    mode: crate::exchange::CopyMode,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    lease: String,
}

struct HeldExchange {
    key: String,
    // These are Windows file/ancestor handles with write/delete denied for
    // the whole OS drag. They never cross out of this process.
    _files: Vec<refshelf_core::ExportFile>,
}

#[derive(Default)]
struct ExchangeState {
    serial: u64,
    held: Option<HeldExchange>,
}
fn dispatch(
    root: &Path,
    exchange: &mut ExchangeState,
    method: &str,
    params: Value,
    mut on_progress: impl FnMut(Progress),
) -> Result<Value, Failure> {
    let read = || Library::open_read_only(root).map_err(Failure::from);
    let write = || Library::open(root).map_err(Failure::from);
    match method {
        "protocol.info" => {
            parse::<Empty>(params)?;
            Ok(json!({"version":VERSION}))
        }
        "library.info" => {
            parse::<Empty>(params)?;
            Ok(json!(read()?.info()?))
        }
        "catalog.search" | "catalog.selection" => {
            let Search {
                query,
                page,
                sort,
                edge,
            } = parse(params)?;
            let library = read()?;
            if method == "catalog.selection" {
                if edge.is_some() {
                    return Err(Failure::new(
                        "invalid_params",
                        "Selection does not take an edge",
                    ));
                }
                Ok(json!(library.selection_ordered(&query, &page, sort)?))
            } else {
                let found = match edge {
                    Some(Edge::Last) => library.search_ordered_last(&query, &page, sort)?,
                    None => library.search_ordered(&query, &page, sort)?,
                };
                Ok(search_response(found, backwards(edge, &page)))
            }
        }
        "notification.list" => {
            parse::<Empty>(params)?;
            Ok(json!(read()?.notifications()?))
        }
        "notification.read_all" => {
            let Ids { ids } = parse(params)?;
            Ok(json!({"affected":write()?.mark_notifications_read(&ids)?}))
        }
        "notification.read" => {
            let Id { id } = parse(params)?;
            write()?.mark_notification_read(&id)?;
            Ok(json!({"read":id}))
        }
        "item.info" => {
            let Id { id } = parse(params)?;
            Ok(json!(read()?.item_info(&id)?))
        }
        "item.preview" => {
            let Id { id } = parse(params)?;
            preview(root, &read()?, &id)
        }
        "clipboard.copy" => {
            let ClipboardCopy { ids, mode } = parse(params)?;
            if ids.len() > 8192 || !mode.valid_count(&ids) {
                return Err(Failure::new(
                    "invalid_params",
                    "Invalid clipboard selection",
                ));
            }
            Ok(json!(crate::exchange::copy(root, &ids, mode)?))
        }
        "exchange.resolve" => {
            let Ids { ids } = parse(params)?;
            if ids.len() > 8192 {
                return Err(Failure::new("invalid_params", "Too many selected files"));
            }
            if exchange.held.is_some() {
                return Err(Failure::new("busy", "Another drag is still active"));
            }
            let report = read()?.resolve_export(&ids, None)?;
            if !report.failed.is_empty() || report.files.is_empty() {
                return Ok(json!({"files":[],"failed":report.failed,"lease":null}));
            }
            exchange.serial = exchange
                .serial
                .checked_add(1)
                .ok_or_else(|| Failure::new("storage_error", "No more export leases"))?;
            let key = format!("exchange-{}", exchange.serial);
            let result = json!({"files":report.files,"failed":[],"lease":key});
            exchange.held = Some(HeldExchange {
                key,
                _files: report.files,
            });
            Ok(result)
        }
        "exchange.release" => {
            let Release { lease } = parse(params)?;
            let matches = exchange.held.as_ref().is_some_and(|held| held.key == lease);
            if matches {
                exchange.held = None;
            }
            Ok(json!({"released":matches}))
        }
        "item.assign" => {
            let ItemAssign { ids, patch } = parse(params)?;
            check_nonempty(&ids)?;
            Ok(json!({"affected":write()?.update_assignments(&ids,&patch)?}))
        }
        "item.metadata" => {
            let Ids { ids } = parse(params)?;
            check_nonempty(&ids)?;
            Ok(json!(read()?.summarize_item_metadata(&ids)?))
        }
        "item.edit_many" => {
            let edit: ItemEditMany = parse(params)?;
            let (ids, edit, expected_revision) = match &edit {
                ItemEditMany::Note {
                    ids,
                    note,
                    expected_revision,
                } => (ids, ItemMetadataEdit::Note(note), *expected_revision),
                ItemEditMany::Favorite {
                    ids,
                    favorite,
                    expected_revision,
                } => (
                    ids,
                    ItemMetadataEdit::Favorite(*favorite),
                    *expected_revision,
                ),
            };
            check_nonempty(ids)?;
            Ok(json!({"affected":write()?.edit_item_metadata(ids,edit,expected_revision)?}))
        }
        "item.edit" => {
            let ItemEdit { id, note, favorite } = parse(params)?;
            if note.is_none() && favorite.is_none() {
                return Err(Failure::new("invalid_params", "No item changes requested"));
            }
            Ok(json!(write()?.edit_item(&id, note.as_deref(), favorite)?))
        }
        "item.rename" => {
            let IdName { id, name } = parse(params)?;
            Ok(json!(write()?.rename(&id, &name)?))
        }
        "item.import" => {
            let Import {
                sources,
                tags,
                collections,
                video_validation,
                progress,
            } = parse(params)?;
            if sources.is_empty()
                || sources.len() > MAX_IMPORTS
                || sources.iter().any(|source| !source.path.is_absolute())
            {
                return Err(Failure::new(
                    "invalid_params",
                    "Expected 1–512 approved absolute import paths",
                ));
            }
            let sources = sources
                .into_iter()
                .map(|source| ImportInput {
                    path: source.path,
                    name: source.name,
                })
                .collect();
            let library = write()?;
            let request = ImportRequest {
                sources,
                tags,
                collections,
                ..Default::default()
            };
            let mode = video_validation.into();
            let report = if progress {
                library.import_with_progress(request, mode, |event| {
                    on_progress(Progress::Import(event))
                })
            } else {
                library.import_with_video_validation(request, mode)
            };
            Ok(json!(report))
        }
        "source.list" => {
            parse::<Empty>(params)?;
            Ok(json!(read()?.sources()?))
        }
        "source.add" => {
            let SourceAdd { path } = parse(params)?;
            if !path.is_absolute() {
                return Err(Failure::new(
                    "invalid_params",
                    "Expected an approved absolute source path",
                ));
            }
            Ok(json!(write()?.add_source(&path)?))
        }
        "source.remove" => {
            let Id { id } = parse(params)?;
            write()?.remove_source(&id)?;
            Ok(json!({"removed":id}))
        }
        "source.scan" => {
            let SourceScan { id, progress } = parse(params)?;
            let observer = RefCell::new(&mut on_progress);
            let emit = |event| observer.borrow_mut()(Progress::Source(event));
            Ok(json!(write()?.update(UpdateRequest {
                source_id: id,
                video_validation: Some(VideoValidation::Quick),
                source_progress: progress.then_some(&emit as &dyn Fn(SourceProgress)),
                ..Default::default()
            })?))
        }
        "item.trash" => {
            let Ids { ids } = parse(params)?;
            check_nonempty(&ids)?;
            Ok(json!(write()?.trash(&ids, None)))
        }
        "tag.list" | "collection.list" | "smart.list" => {
            parse::<Empty>(params)?;
            let library = read()?;
            Ok(match method {
                "tag.list" => json!(library.tags()?),
                "collection.list" => json!(library.collections()?),
                _ => json!(library.smart_collections()?),
            })
        }
        "tag.create" | "collection.create" => {
            let Name { name } = parse(params)?;
            let library = write()?;
            Ok(if method == "tag.create" {
                json!(library.create_tag(&name)?)
            } else {
                json!(library.create_collection(&name)?)
            })
        }
        "tag.rename" | "collection.rename" => {
            let IdName { id, name } = parse(params)?;
            let library = write()?;
            Ok(if method == "tag.rename" {
                json!(library.rename_tag(&id, &name)?)
            } else {
                json!(library.rename_collection(&id, &name)?)
            })
        }
        "tag.delete" => {
            let TagDelete {
                id,
                update_dependents,
            } = parse(params)?;
            let library = write()?;
            if let Some(expected) = update_dependents {
                library.delete_tag_updating_dependents(&id, &expected)?;
            } else {
                library.delete_tag(&id)?;
            }
            Ok(json!({"deleted":id}))
        }
        "collection.delete" | "smart.delete" => {
            let Id { id } = parse(params)?;
            let library = write()?;
            if method == "collection.delete" {
                library.delete_collection(&id)?;
            } else {
                library.delete_smart_collection(&id)?;
            }
            Ok(json!({"deleted":id}))
        }
        "smart.create" => {
            let SmartCreate { name, query } = parse(params)?;
            Ok(json!(write()?.create_smart_collection(&name, &query)?))
        }
        "smart.update" => {
            let SmartUpdate { id, name, query } = parse(params)?;
            Ok(json!(write()?.update_smart_collection(&id, &name, &query)?))
        }
        "smart.search" | "smart.selection" => {
            let SmartSearch {
                id,
                page,
                sort,
                edge,
            } = parse(params)?;
            let library = read()?;
            if method == "smart.selection" {
                if edge.is_some() {
                    return Err(Failure::new(
                        "invalid_params",
                        "Selection does not take an edge",
                    ));
                }
                Ok(json!(
                    library.select_smart_collection_ordered(&id, &page, sort)?
                ))
            } else {
                let found = match edge {
                    Some(Edge::Last) => library.search_smart_collection_last(&id, &page, sort)?,
                    None => library.search_smart_collection_ordered(&id, &page, sort)?,
                };
                Ok(search_response(found, backwards(edge, &page)))
            }
        }
        _ => Err(Failure::new("method_not_found", "Unknown IPC method")),
    }
}

fn send(output: &mut impl Write, value: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *output, value)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn run(
    root: &Path,
    mut input: impl BufRead,
    mut output: impl Write,
    mut revision: i64,
) -> io::Result<()> {
    let mut line = Vec::new();
    let mut exchange = ExchangeState::default();
    loop {
        line.clear();
        // Take limits allocation even if a writer never sends a newline.
        let len = Read::by_ref(&mut input)
            .take((MAX_FRAME + 1) as u64)
            .read_until(b'\n', &mut line)?;
        if len == 0 {
            return Ok(());
        }
        if len > MAX_FRAME {
            send(
                &mut output,
                &json!({"id":null,"error":Failure::new("frame_too_large","Maximum request is 1 MiB")}),
            )?;
            return Ok(());
        }
        let request: Request = match serde_json::from_slice::<Request>(&line) {
            Ok(request) if !request.id.is_empty() && request.id.len() <= 128 => request,
            _ => {
                send(
                    &mut output,
                    &json!({"id":null,"error":Failure::new("invalid_request","Expected one JSON request with a string id")}),
                )?;
                continue;
            }
        };
        let mut progress_error = None;
        let result = dispatch(
            root,
            &mut exchange,
            &request.method,
            request.params,
            |progress| {
                // A failed output pipe must not change an ongoing operation.
                if progress_error.is_none() {
                    let frame = match progress {
                        Progress::Import(data) => {
                            json!({"event":"import.progress","id":request.id,"data":data})
                        }
                        Progress::Source(data) => {
                            json!({"event":"source.progress","id":request.id,"data":data})
                        }
                    };
                    progress_error = send(&mut output, &frame).err();
                }
            },
        );
        if let Some(error) = progress_error {
            return Err(error);
        }
        let response = match result {
            Ok(result) => json!({"id":request.id,"result":result}),
            Err(error) => json!({"id":request.id,"error":error}),
        };
        send(&mut output, &response)?;
        let observed = if request.method == "library.info" {
            response["result"]["catalog_revision"].as_i64()
        } else {
            Library::open_read_only(root)
                .and_then(|library| library.info())
                .ok()
                .map(|info| info.catalog_revision)
        };
        if let Some(observed) = observed
            && observed != revision
        {
            revision = observed;
            send(
                &mut output,
                &json!({"event":"catalog.changed","data":{"catalog_revision":revision}}),
            )?;
        }
    }
}

pub(super) fn command(root: &Path) -> ExitCode {
    if !root.is_absolute() {
        return super::failure(
            true,
            2,
            "usage",
            "Usage: refshelf serve <absolute-approved-library-path>",
        );
    }
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(error) => return super::core_failure(true, error.into()),
    };
    let info = match Library::open_read_only(&root).and_then(|library| library.info()) {
        Ok(info) => info,
        Err(error) => return super::core_failure(true, error),
    };
    match run(
        &root,
        io::stdin().lock(),
        io::stdout().lock(),
        info.catalog_revision,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => super::core_failure(true, error.into()),
    }
}
