use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use refshelf_core::{Error, Library};
use serde_json::json;

const USAGE: &str = "Usage: refshelf library <init|info|check> <path> [--json]";

fn main() -> ExitCode {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let json = args.last().is_some_and(|arg| arg == "--json");
    if json {
        args.pop();
    }
    if args.len() == 1 && args[0] == "--help" && !json {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let [group, action, path] = args.as_slice() else {
        return failure(json, 2, "usage", USAGE);
    };
    if group != "library" || path.is_empty() || path == "--help" || path == "--json" {
        return failure(json, 2, "usage", USAGE);
    }

    let result = match action.to_str() {
        Some("init") => Library::init(Path::new(path)).and_then(|library| library.info()),
        Some("info") => Library::open_read_only(Path::new(path)).and_then(|library| library.info()),
        Some("check") => {
            Library::open_read_only(Path::new(path)).and_then(|library| library.check())
        }
        _ => return failure(json, 2, "usage", USAGE),
    };
    let info = match result {
        Ok(info) => info,
        Err(error) => return core_failure(json, error),
    };
    let mut out = io::stdout().lock();
    let checked = action == "check";
    let output = if json {
        let mut output = json!(info);
        if checked {
            output["integrity"] = json!("ok");
        }
        writeln!(out, "{output}")
    } else {
        writeln!(
            out,
            "Library {}\nFormat {} | schema {} | API {}\nCatalog revision {}\nSettings {}{}",
            info.library_id,
            info.format_version,
            info.schema_version,
            info.api_version,
            info.catalog_revision,
            info.settings,
            if checked { "\nIntegrity: ok" } else { "" },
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
