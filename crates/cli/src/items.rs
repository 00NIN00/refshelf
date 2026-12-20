use std::{
    ffi::OsString,
    fmt::Write as _,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::atomic::AtomicBool,
};

use refshelf_core::{ImportRequest, Library};
use serde_json::{Value, json};

use super::{USAGE, core_failure, failure};

fn invalid(machine: bool) -> ExitCode {
    failure(machine, 2, "usage", USAGE)
}

pub(super) fn emit(machine: bool, value: Value, text: &str, status: ExitCode) -> ExitCode {
    let mut stdout = io::stdout().lock();
    let result = if machine {
        writeln!(stdout, "{value}")
    } else {
        write!(stdout, "{text}")
    };
    match result {
        Ok(()) => status,
        Err(error) => core_failure(machine, error.into()),
    }
}

pub(super) fn item(args: &[OsString], machine: bool) -> ExitCode {
    let [action, root, id, rest @ ..] = args else {
        return invalid(machine);
    };
    if action == "trash" {
        let mut ids = Vec::with_capacity(rest.len() + 1);
        for value in std::iter::once(id).chain(rest.iter()) {
            let Some(value) = value.to_str().filter(|v| !v.is_empty()) else {
                return invalid(machine);
            };
            ids.push(value.to_owned());
        }
        #[cfg(windows)]
        if let Err(error) = install_cancel_handler() {
            return core_failure(machine, error.into());
        }
        return match Library::open(Path::new(root)) {
            Ok(library) => {
                let report = library.trash(&ids, Some(&CANCEL));
                let status = if report.failed.is_empty() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(10)
                };
                let text = format!("{}\n", serde_json::to_string_pretty(&report).unwrap());
                emit(machine, json!(report), &text, status)
            }
            Err(error) => core_failure(machine, error),
        };
    }
    let Some(id) = id.to_str().filter(|id| !id.is_empty()) else {
        return invalid(machine);
    };
    let root = Path::new(root);
    let result = match (action.to_str(), rest) {
        (Some("info"), []) => {
            Library::open_read_only(root).and_then(|library| library.item_info(id))
        }
        (Some("rename"), [name]) => {
            let Some(name) = name.to_str() else {
                return invalid(machine);
            };
            Library::open(root).and_then(|library| library.rename(id, name))
        }
        _ => return invalid(machine),
    };
    match result {
        Ok(item) => {
            let path = item
                .own_path
                .as_deref()
                .or(item.external_path.as_deref())
                .unwrap_or("unavailable");
            let text = format!(
                "{}  {}  [{}]\n{}\nTags: {}\nCollections: {}\nFavorite: {}\nNote: {}\n",
                item.id,
                item.name,
                item.state,
                path,
                item.tags.join(", "),
                item.collections.join(", "),
                item.favorite,
                item.note
            );
            emit(machine, json!(item), &text, ExitCode::SUCCESS)
        }
        Err(error) => core_failure(machine, error),
    }
}

static CANCEL: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
fn install_cancel_handler() -> io::Result<()> {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };

    unsafe extern "system" fn cancel(event: u32) -> i32 {
        if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            CANCEL.store(true, Ordering::Relaxed);
            1
        } else {
            0
        }
    }
    // Windows invokes a static callback that only sets an atomic flag.
    if unsafe { SetConsoleCtrlHandler(Some(cancel), 1) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) fn import(args: &[OsString], machine: bool) -> ExitCode {
    let Some((root, mut rest)) = args.split_first() else {
        return invalid(machine);
    };
    let mut request = ImportRequest {
        cancel: Some(&CANCEL),
        ..Default::default()
    };
    let mut literal = false;
    while let Some((arg, tail)) = rest.split_first() {
        rest = tail;
        if !literal && arg == "--" {
            literal = true;
        } else if !literal && arg.to_string_lossy().starts_with("--") {
            let Some((value, tail)) = rest.split_first().filter(|(value, _)| !value.is_empty())
            else {
                return invalid(machine);
            };
            rest = tail;
            match arg.to_str() {
                Some("--ffmpeg") => request.ffmpeg = Some(PathBuf::from(value)),
                Some("--heif-directory") => request.heif_directory = Some(PathBuf::from(value)),
                Some("--tag" | "--collection") => {
                    let Some(id) = value.to_str() else {
                        return invalid(machine);
                    };
                    if arg == "--tag" {
                        request.tags.push(id.into())
                    } else {
                        request.collections.push(id.into())
                    }
                }
                _ => return invalid(machine),
            }
        } else if !arg.is_empty() {
            request.sources.push(PathBuf::from(arg).into());
        } else {
            return invalid(machine);
        }
    }
    if request.sources.is_empty() {
        return invalid(machine);
    }
    #[cfg(windows)]
    if let Err(error) = install_cancel_handler() {
        return core_failure(machine, error.into());
    }
    let report = match Library::open(Path::new(root)) {
        Ok(library) => library.import(request),
        Err(error) => return core_failure(machine, error),
    };
    let mut text = String::new();
    if !machine {
        for (status, items) in [
            ("added", &report.added),
            ("promoted", &report.promoted),
            ("duplicate", &report.duplicate),
        ] {
            for item in items {
                let status = if item.restored { "restored" } else { status };
                let _ = writeln!(
                    text,
                    "{status}\t{}\t{}\t{}",
                    item.id, item.own_path, item.source
                );
            }
        }
        for item in &report.failed {
            let _ = writeln!(
                text,
                "failed\t{}\t{}\t{}",
                item.source, item.code, item.message
            );
        }
    }
    let status = if report.failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(10)
    };
    emit(machine, json!(report), &text, status)
}

pub(super) fn update(args: &[OsString], machine: bool) -> ExitCode {
    let Some((root, mut rest)) = args.split_first() else {
        return invalid(machine);
    };
    let progress = |path: &Path| {
        if !machine {
            eprintln!("Scanning: {}", path.display());
        }
    };
    let mut request = refshelf_core::UpdateRequest {
        progress: Some(&progress),
        cancel: Some(&CANCEL),
        ..Default::default()
    };
    while let Some((arg, tail)) = rest.split_first() {
        let Some((value, tail)) = tail.split_first() else {
            return invalid(machine);
        };
        rest = tail;
        match arg.to_str() {
            Some("--source") => request.source_id = value.to_str().map(str::to_owned),
            Some("--ffmpeg") => request.ffmpeg = Some(PathBuf::from(value)),
            Some("--heif-directory") => request.heif_directory = Some(PathBuf::from(value)),
            _ => return invalid(machine),
        }
    }
    #[cfg(windows)]
    if let Err(error) = install_cancel_handler() {
        return core_failure(machine, error.into());
    }
    let result = Library::open(Path::new(root)).and_then(|library| library.update(request));
    match result {
        Ok(report) => {
            let status = if report.failures.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(10)
            };
            let text = format!("{}\n", serde_json::to_string_pretty(&report).unwrap());
            emit(machine, json!(report), &text, status)
        }
        Err(error) => core_failure(machine, error),
    }
}
