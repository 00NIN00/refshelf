use refshelf_core::{Error, ExportFailure, Library};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::{self, Read},
    path::Path,
    process::ExitCode,
};

pub(super) const CLIPBOARD_USAGE: &str =
    "refshelf clipboard copy <library> [--active-pixels] <item-ids...> [--json]";
const NATIVE_USAGE: &str =
    "refshelf exchange-native <copy-files|copy-pixels|paste|drag-files|thumbnail|thumbnail-worker>";
const MAX_NATIVE_REQUEST: u64 = 1024 * 1024;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum CopyMode {
    Files,
    ActivePixels,
}

impl CopyMode {
    pub fn valid_count(self, ids: &[String]) -> bool {
        !ids.is_empty() && (matches!(self, Self::Files) || ids.len() == 1)
    }
}

#[derive(Default, Serialize)]
pub(super) struct ClipboardReport {
    pub copied: Vec<String>,
    pub failed: Vec<ExportFailure>,
}

pub(super) fn copy(root: &Path, ids: &[String], mode: CopyMode) -> Result<ClipboardReport, Error> {
    let report = Library::open_read_only(root)?.resolve_export(ids, None)?;
    if !report.failed.is_empty() {
        let mut failed = report.failed;
        failed.extend(report.files.into_iter().map(|file| ExportFailure {
            id: file.id,
            code: "selection_incomplete",
            message: "Nothing was copied because another selected file is unavailable".into(),
        }));
        return Ok(ClipboardReport {
            copied: Vec::new(),
            failed,
        });
    }
    let one_static = matches!(mode, CopyMode::ActivePixels)
        && report
            .files
            .first()
            .is_some_and(|file| !matches!(file.media_type.as_str(), "gif" | "mp4" | "webm"));
    let path_for_native = |path: &Path| {
        let name = path.to_string_lossy();
        // Catalog exports only admit a local drive. CF_HDROP consumers such as
        // Explorer expect the conventional spelling, not a verbatim prefix.
        name.strip_prefix(r"\\?\").unwrap_or(&name).to_owned()
    };
    let result = if one_static {
        #[cfg(target_os = "linux")]
        {
            refshelf_core::exchange_native::copy_export_pixels(&report.files[0])
        }
        #[cfg(not(target_os = "linux"))]
        {
            run_native(
                "copy-pixels",
                &json!({"path":path_for_native(&report.files[0].path)}),
            )
        }
    } else {
        let paths: Vec<_> = report
            .files
            .iter()
            .map(|file| path_for_native(&file.path))
            .collect();
        run_native("copy-files", &json!({"paths":paths}))
    };
    match result {
        Ok(_) => Ok(ClipboardReport {
            copied: report.files.into_iter().map(|file| file.id).collect(),
            failed: Vec::new(),
        }),
        Err(message) => Ok(ClipboardReport {
            copied: Vec::new(),
            failed: report
                .files
                .into_iter()
                .map(|file| ExportFailure {
                    id: file.id,
                    code: "clipboard_failed",
                    message: message.clone(),
                })
                .collect(),
        }),
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn run_native(op: &str, input: &Value) -> Result<Value, String> {
    refshelf_core::exchange_native::run(op, input)
}
#[cfg(not(any(windows, target_os = "linux")))]
fn run_native(_op: &str, _input: &Value) -> Result<Value, String> {
    Err("Native media exchange requires Windows".into())
}

pub(super) fn standalone(args: &[OsString], machine: bool) -> ExitCode {
    let [action, root, tail @ ..] = args else {
        return super::failure(machine, 2, "usage", CLIPBOARD_USAGE);
    };
    if action != "copy" {
        return super::failure(machine, 2, "usage", CLIPBOARD_USAGE);
    }
    let (mode, raw_ids) = if tail.first().is_some_and(|arg| arg == "--active-pixels") {
        (CopyMode::ActivePixels, &tail[1..])
    } else {
        (CopyMode::Files, tail)
    };
    let ids = raw_ids
        .iter()
        .map(|arg| {
            arg.to_str()
                .filter(|id| !id.starts_with("--"))
                .map(str::to_owned)
        })
        .collect::<Option<Vec<_>>>();
    let Some(ids) = ids.filter(|ids| mode.valid_count(ids)) else {
        return super::failure(machine, 2, "usage", CLIPBOARD_USAGE);
    };
    let report = match copy(Path::new(root), &ids, mode) {
        Ok(report) => report,
        Err(error) => return super::core_failure(machine, error),
    };
    let status = if report.failed.is_empty() { 0 } else { 10 };
    let message = if report.failed.is_empty() {
        format!("Copied {} item(s) to clipboard\n", report.copied.len())
    } else {
        let mut message = String::from("Nothing copied:\n");
        for failure in &report.failed {
            message.push_str(&format!("{}: {}\n", failure.id, failure.message));
        }
        message
    };
    super::items::emit(machine, json!(report), &message, ExitCode::from(status))
}

// Trusted Electron main / local terminal only. Do not expose this command or
// raw path arguments through the renderer's preload API.
pub(super) fn native(args: &[OsString]) -> ExitCode {
    let [operation] = args else {
        return super::failure(true, 2, "usage", NATIVE_USAGE);
    };
    let Some(op) = operation.to_str().filter(|op| {
        matches!(
            *op,
            "copy-files"
                | "copy-pixels"
                | "paste"
                | "drag-files"
                | "thumbnail"
                | "thumbnail-worker"
        )
    }) else {
        return super::failure(true, 2, "usage", NATIVE_USAGE);
    };
    if op == "thumbnail-worker" {
        return thumbnail_worker();
    }
    let mut bytes = Vec::new();
    if let Err(error) = io::stdin()
        .lock()
        .take(MAX_NATIVE_REQUEST + 1)
        .read_to_end(&mut bytes)
    {
        return super::core_failure(true, error.into());
    }
    if bytes.len() as u64 > MAX_NATIVE_REQUEST {
        return super::failure(true, 3, "invalid_params", "Maximum request is 1 MiB");
    }
    let input = match serde_json::from_slice::<Value>(&bytes) {
        Ok(input) if input.is_object() => input,
        _ => return super::failure(true, 3, "invalid_params", "Expected one JSON object"),
    };
    #[cfg(any(windows, target_os = "linux"))]
    if op == "thumbnail" {
        use io::Write;
        return match refshelf_core::thumbnail_png(&input) {
            Ok(png) if io::stdout().lock().write_all(&png).is_ok() => ExitCode::SUCCESS,
            Ok(_) => ExitCode::from(6),
            Err(_) => {
                eprintln!("Thumbnail unavailable");
                ExitCode::from(6)
            }
        };
    }
    match run_native(op, &input) {
        Ok(result) => super::items::emit(true, result, "", ExitCode::SUCCESS),
        Err(message) => super::failure(true, 6, "native_exchange_failed", &message),
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn thumbnail_worker() -> ExitCode {
    use io::{BufRead, Write};

    // Main sends only approved absolute paths and one job at a time. A reply
    // is a BE u32 length followed by bounded PNG bytes (zero on decode error).
    const INPUT_LIMIT: u64 = 64 * 1024;
    const OUTPUT_LIMIT: usize = 1_153_433;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut frame = Vec::new();
    loop {
        frame.clear();
        let size = match (&mut input)
            .take(INPUT_LIMIT + 1)
            .read_until(b'\n', &mut frame)
        {
            Ok(0) => return ExitCode::SUCCESS,
            Ok(size) if size as u64 <= INPUT_LIMIT && frame.ends_with(b"\n") => size,
            _ => return ExitCode::from(6),
        };
        let png = serde_json::from_slice::<Value>(&frame[..size - 1])
            .ok()
            .and_then(|request| refshelf_core::thumbnail_png(&request).ok())
            .filter(|png| png.len() <= OUTPUT_LIMIT)
            .unwrap_or_default();
        if output
            .write_all(&(png.len() as u32).to_be_bytes())
            .and_then(|()| output.write_all(&png))
            .and_then(|()| output.flush())
            .is_err()
        {
            return ExitCode::from(6);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn thumbnail_worker() -> ExitCode {
    ExitCode::from(6)
}
