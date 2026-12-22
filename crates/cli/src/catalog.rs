use refshelf_core::{AssignmentPatch, Error, ItemMetadataEdit, Library, Page, QuerySpec};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{ffi::OsString, fs, path::Path, process::ExitCode};

pub(super) const USAGE: &str = "Catalog commands (append --json for machine output):
  refshelf notification <list|read> <library> [id]
  refshelf source <list|add|remove> <library> [path|id]
  refshelf source cleanup <library> <item-ids...>
  refshelf tag <list|create|rename|delete> <library> [id] [name]
  refshelf collection <list|create|rename|delete> <library> [id] [name]
  refshelf item assign <library> <patch.json> <item-ids...>
  refshelf item edit <library> <item-id> <note|favorite> <text|true|false>
  refshelf item metadata <library> <item-ids...>
  refshelf item edit-many <library> <note|favorite> <text|true|false> [--expected-revision <revision>] <item-ids...>
  refshelf search <library> <query.json> [page.json]
  refshelf smart list <library>
  refshelf smart create <library> <name> <query.json>
  refshelf smart update <library> <id> <name> <query.json>
  refshelf smart delete <library> <id>
  refshelf smart search <library> <id> [page.json]";

type Failure = (u8, &'static str, String);
fn core(error: Error) -> Failure {
    (
        error.code().exit_code(),
        error.code().as_str(),
        error.to_string(),
    )
}
fn usage() -> Failure {
    (2, "usage", USAGE.into())
}
fn load<T: DeserializeOwned>(path: &str) -> Result<T, Failure> {
    let bytes = fs::read(path).map_err(|error| core(error.into()))?;
    // Windows editors may write a UTF-8 BOM.
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        .map_err(|error| (3, "invalid_query", format!("Invalid JSON input: {error}")))
}
fn page(rest: &[&str]) -> Result<Page, Failure> {
    match rest {
        [] => Ok(Page::default()),
        [path] => load(path),
        _ => Err(usage()),
    }
}

fn run(group: &str, args: &[&str]) -> Result<Value, Failure> {
    if group == "search" {
        let [root, query, rest @ ..] = args else {
            return Err(usage());
        };
        let query: QuerySpec = load(query)?;
        let page = page(rest)?;
        return Library::open_read_only(Path::new(root))
            .and_then(|library| library.search(&query, &page))
            .map(|result| json!(result))
            .map_err(core);
    }
    let [action, root, rest @ ..] = args else {
        return Err(usage());
    };
    let read = matches!(*action, "list" | "search" | "metadata");
    let library = if read {
        Library::open_read_only(Path::new(root))
    } else {
        Library::open(Path::new(root))
    }
    .map_err(core)?;
    let result = match (group, *action, rest) {
        ("notification", "list", []) => json!(library.notifications().map_err(core)?),
        ("notification", "read", [id]) => {
            library.mark_notification_read(id).map_err(core)?;
            json!({"read":id})
        }
        ("source", "cleanup", ids) if !ids.is_empty() => json!(
            library
                .cleanup_missing(&ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>())
                .map_err(core)?
        ),
        ("source", "list", []) => json!(library.sources().map_err(core)?),
        ("source", "add", [path]) => json!(library.add_source(Path::new(path)).map_err(core)?),
        ("source", "remove", [id]) => {
            library.remove_source(id).map_err(core)?;
            json!({"removed":id})
        }
        ("tag", "list", []) => json!(library.tags().map_err(core)?),
        ("tag", "create", [name]) => json!(library.create_tag(name).map_err(core)?),
        ("tag", "rename", [id, name]) => json!(library.rename_tag(id, name).map_err(core)?),
        ("tag", "delete", [id]) => {
            library.delete_tag(id).map_err(core)?;
            json!({"deleted":id})
        }
        ("collection", "list", []) => json!(library.collections().map_err(core)?),
        ("collection", "create", [name]) => json!(library.create_collection(name).map_err(core)?),
        ("collection", "rename", [id, name]) => {
            json!(library.rename_collection(id, name).map_err(core)?)
        }
        ("collection", "delete", [id]) => {
            library.delete_collection(id).map_err(core)?;
            json!({"deleted":id})
        }
        ("smart", "list", []) => json!(library.smart_collections().map_err(core)?),
        ("smart", "create", [name, path]) => json!(
            library
                .create_smart_collection(name, &load(path)?)
                .map_err(core)?
        ),
        ("smart", "update", [id, name, path]) => json!(
            library
                .update_smart_collection(id, name, &load(path)?)
                .map_err(core)?
        ),
        ("smart", "delete", [id]) => {
            library.delete_smart_collection(id).map_err(core)?;
            json!({"deleted":id})
        }
        ("smart", "search", [id, rest @ ..]) => json!(
            library
                .search_smart_collection(id, &page(rest)?)
                .map_err(core)?
        ),
        ("item", "edit", [id, "note", text]) => {
            json!(library.edit_item(id, Some(text), None).map_err(core)?)
        }
        ("item", "edit", [id, "favorite", value]) if matches!(*value, "true" | "false") => json!(
            library
                .edit_item(id, None, Some(*value == "true"))
                .map_err(core)?
        ),
        ("item", "metadata", ids) if !ids.is_empty() => {
            let ids = ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
            json!(library.summarize_item_metadata(&ids).map_err(core)?)
        }
        ("item", "edit-many", [field, value, rest @ ..]) => {
            let edit = match (*field, *value) {
                ("note", text) => ItemMetadataEdit::Note(text),
                ("favorite", "true") => ItemMetadataEdit::Favorite(true),
                ("favorite", "false") => ItemMetadataEdit::Favorite(false),
                _ => return Err(usage()),
            };
            let (expected_revision, ids) = match rest {
                ["--expected-revision", value, ids @ ..] => (
                    Some(
                        value
                            .parse::<i64>()
                            .ok()
                            .filter(|value| *value >= 0)
                            .ok_or_else(usage)?,
                    ),
                    ids,
                ),
                _ => (None, rest),
            };
            if ids.is_empty() {
                return Err(usage());
            }
            let ids = ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
            json!({"affected":library.edit_item_metadata(&ids,edit,expected_revision).map_err(core)?})
        }
        ("item", "assign", [path, ids @ ..]) if !ids.is_empty() => {
            let patch: AssignmentPatch = load(path)?;
            json!({"changed_links":library.update_assignments(&ids.iter().map(|id|(*id).to_owned()).collect::<Vec<_>>(),&patch).map_err(core)?})
        }
        _ => return Err(usage()),
    };
    Ok(result)
}

pub(super) fn command(group: &str, args: &[OsString], machine: bool) -> ExitCode {
    let args: Option<Vec<_>> = args.iter().map(|arg| arg.to_str()).collect();
    let result = args.ok_or_else(usage).and_then(|args| run(group, &args));
    match result {
        Ok(value) => {
            let text = if let Some(items) = value.get("items").and_then(Value::as_array) {
                let mut text = format!(
                    "Found: {} | catalog revision {}\n",
                    value["total"], value["catalog_revision"]
                );
                for item in items {
                    text.push_str(&format!(
                        "{}  {}\n",
                        item["id"].as_str().unwrap_or(""),
                        item["name"].as_str().unwrap_or("")
                    ));
                }
                if !value["next_page"].is_null() {
                    text.push_str("More results: use next_page from JSON output.\n");
                }
                text
            } else if let Some(entities) = value.as_array() {
                entities
                    .iter()
                    .map(|entity| {
                        format!(
                            "{}  {}\n",
                            entity["id"].as_str().unwrap_or(""),
                            entity["name"]
                                .as_str()
                                .or_else(|| entity["path"].as_str())
                                .unwrap_or("")
                        )
                    })
                    .collect()
            } else {
                format!("{}\n", serde_json::to_string_pretty(&value).unwrap())
            };
            super::items::emit(machine, value, &text, ExitCode::SUCCESS)
        }
        Err((exit, code, message)) => super::failure(machine, exit, code, &message),
    }
}
