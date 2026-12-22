use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use refshelf_core::{Error, Library};
mod backup;
mod catalog;
mod exchange;
mod items;
mod release_info;
mod serve;
use serde_json::json;

const USAGE: &str = "Usage: refshelf serve <absolute-approved-library-path>\n       refshelf library <init|info|check> <path> [--json]\n       refshelf library recover <source> <new-destination> [--json]\n       refshelf import <library> [--tag <id>] [--collection <id>] [--ffmpeg <exe>] [--heif-directory <dir>] <files...> [--json]\n       refshelf item info <library> <id> [--json]\n       refshelf item rename <library> <id> <new-stem> [--json]\n       refshelf item trash <library> <item-ids...> [--json]";

fn main() -> ExitCode {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let json = args.last().is_some_and(|arg| arg == "--json");
    if json {
        args.pop();
    }
    if args.len() == 1 && (args[0] == "--version" || args[0] == "-V") {
        return release_info::version(json);
    }
    if args.len() == 1 && args[0] == "capabilities" {
        return release_info::capabilities(json);
    }
    if args.len() == 1 && args[0] == "--help" && !json {
        println!(
            "{USAGE}\n{}\n{}\n{}\n{}",
            catalog::USAGE,
            exchange::CLIPBOARD_USAGE,
            backup::USAGE,
            release_info::USAGE
        );
        return ExitCode::SUCCESS;
    }
    if let Some(group) = args.first().and_then(|arg| arg.to_str())
        && (matches!(
            group,
            "tag" | "collection" | "smart" | "search" | "source" | "notification"
        ) || (group == "item"
            && args
                .get(1)
                .and_then(|action| action.to_str())
                .is_some_and(|action| {
                    matches!(action, "edit" | "assign" | "metadata" | "edit-many")
                })))
    {
        return catalog::command(group, &args[1..], json);
    }
    match args.as_slice() {
        [group, tail @ ..] if group == "backup" => return backup::command(tail, json),
        [group, tail @ ..] if group == "clipboard" => return exchange::standalone(tail, json),
        [group, tail @ ..] if group == "exchange-native" => return exchange::native(tail),
        [group, path] if group == "serve" => return serve::command(Path::new(path)),
        [group, tail @ ..] if group == "update" => return items::update(tail, json),
        [group, tail @ ..] if group == "import" => return items::import(tail, json),
        [group, tail @ ..] if group == "item" => return items::item(tail, json),
        _ => {}
    }
    let [group, action, paths @ ..] = args.as_slice() else {
        return failure(json, 2, "usage", USAGE);
    };
    if group != "library"
        || paths
            .iter()
            .any(|path| path.is_empty() || path == "--help" || path == "--json")
    {
        return failure(json, 2, "usage", USAGE);
    }

    let result = match (action.to_str(), paths) {
        (Some("init"), [path]) => Library::init(Path::new(path)).and_then(|library| library.info()),
        (Some("info"), [path]) => {
            Library::open_read_only(Path::new(path)).and_then(|library| library.info())
        }
        (Some("check"), [path]) => {
            Library::open_read_only(Path::new(path)).and_then(|library| library.check())
        }
        (Some("recover"), [source, destination]) => {
            Library::recover(Path::new(source), Path::new(destination))
        }
        _ => return failure(json, 2, "usage", USAGE),
    };
    let info = match result {
        Ok(info) => info,
        Err(error) => return core_failure(json, error),
    };
    let mut out = io::stdout().lock();
    let recovered = action == "recover";
    let checked = recovered || action == "check";
    let output = if json {
        let mut output = json!(info);
        if checked {
            output["integrity"] = json!("ok");
        }
        if recovered {
            output["recovery"] = json!("rolled_back");
        }
        writeln!(out, "{output}")
    } else {
        writeln!(
            out,
            "Library {}\nFormat {} | schema {} | API {}\nCatalog revision {}\nSettings {}{}{}",
            info.library_id,
            info.format_version,
            info.schema_version,
            info.api_version,
            info.catalog_revision,
            info.settings,
            if checked { "\nIntegrity: ok" } else { "" },
            if recovered {
                "\nRecovery: rolled back in the new library"
            } else {
                ""
            },
        )
    };
    match output {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => core_failure(json, error.into()),
    }
}

fn core_failure(json: bool, error: Error) -> ExitCode {
    failure(
        json,
        error.code().exit_code(),
        error.code().as_str(),
        &error.to_string(),
    )
}

fn failure(machine: bool, exit_code: u8, code: &str, message: &str) -> ExitCode {
    let mut stderr = io::stderr().lock();
    if machine {
        let _ = writeln!(
            stderr,
            "{}",
            json!({"error": {"code": code, "message": message}})
        );
    } else {
        let _ = writeln!(stderr, "{code}: {message}");
    }
    ExitCode::from(exit_code)
}
