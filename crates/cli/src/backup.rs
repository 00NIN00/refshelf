use refshelf_core::{Error, Library};
use serde_json::{Value, json};
use std::{ffi::OsString, path::Path, process::ExitCode};

pub(super) const USAGE: &str = "Backup commands (snapshots contain metadata, not media):
  refshelf backup create <library> [--json]
  refshelf backup list <library> [--json]
  refshelf backup restore <source-library> <snapshot-name> <new-destination> [--json]";

fn list(root: &Path) -> Result<(Value, String), Error> {
    let backups = Library::list_backups(root)?;
    let mut text = String::from("Validated metadata snapshots:\n");
    for info in &backups {
        text.push_str(&format!(
            "{} | revision {} | {} bytes\n",
            info.name, info.catalog_revision, info.bytes
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let automatic_daily = Library::backup_daily_retention(root)?;
        if automatic_daily.paused {
            text.push_str("Automatic daily snapshots paused: retained-name limit reached. Review old snapshots and remove one deliberately to resume; RefShelf never auto-deletes Linux snapshots.\n");
        }
        Ok((
            json!({"backups":backups,"automatic_daily":automatic_daily}),
            text,
        ))
    }
    #[cfg(not(target_os = "linux"))]
    Ok((json!({"backups":backups}), text))
}
fn run(args: &[OsString]) -> Option<Result<(Value, String), Error>> {
    match args {
        [op, root] if op == "create" => Some(
            Library::open_read_only(Path::new(root))
                .and_then(|library| library.create_backup())
                .map(|info| {
                    let text = format!(
                        "Created metadata snapshot {} (revision {})\n",
                        info.name, info.catalog_revision
                    );
                    (json!(info), text)
                }),
        ),
        [op, root] if op == "list" => Some(list(Path::new(root))),
        [op, source, name, destination] if op == "restore" => Some(
            Library::restore_backup(Path::new(source), name.to_str()?, Path::new(destination))
                .map(|report| {
                    let result = json!(report);
                    let text = format!(
                        "Restored metadata into a new library. Originals are verified separately.\n{}\n",
                        serde_json::to_string_pretty(&result).unwrap()
                    );
                    (result, text)
                }),
        ),
        _ => None,
    }
}

pub(super) fn command(args: &[OsString], machine: bool) -> ExitCode {
    match run(args) {
        Some(Ok((result, text))) => super::items::emit(machine, result, &text, ExitCode::SUCCESS),
        Some(Err(error)) => super::core_failure(machine, error),
        None => super::failure(machine, 2, "usage", USAGE),
    }
}
