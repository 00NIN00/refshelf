use refshelf_core::{API_VERSION, CATALOG_SCHEMA_VERSION, FORMAT_VERSION};
use serde_json::{Value, json};
use std::{fs, path::Path, process::ExitCode};

pub(super) const USAGE: &str =
    "       refshelf --version [--json]\n       refshelf capabilities [--json]";

fn version_info() -> Value {
    json!({
        "name":"refshelf",
        "version":env!("CARGO_PKG_VERSION"),
        "api_version":API_VERSION,
        "format_version":FORMAT_VERSION,
        "catalog_schema_version":CATALOG_SCHEMA_VERSION,
    })
}

pub(super) fn version(machine: bool) -> ExitCode {
    let banner = format!("refshelf {}\n", env!("CARGO_PKG_VERSION"));
    super::items::emit(machine, version_info(), &banner, ExitCode::SUCCESS)
}

fn sibling(executable: &Path, name: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    fs::symlink_metadata(executable.with_file_name(name)).is_ok_and(|metadata| {
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return false;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 == 0 // FILE_ATTRIBUTE_REPARSE_POINT
        }
        #[cfg(not(windows))]
        false
    })
}

pub(super) fn capabilities(machine: bool) -> ExitCode {
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(error) => return super::core_failure(machine, error.into()),
    };
    let ffmpeg = if cfg!(target_os = "linux") {
        Path::new("/usr/bin/ffmpeg").is_file()
    } else {
        sibling(&program, "ffmpeg.exe")
    };
    let heif = sibling(&program, "heif.dll");
    let de265 = sibling(&program, "libde265.dll");
    // All format arrays describe implemented paths, not successful decoding.
    // The presence probe never executes a sibling binary or loads a DLL.
    let result = json!({
        "product":version_info(),
        "os":std::env::consts::OS,
        "arch":std::env::consts::ARCH,
        "windows_media_io":cfg!(windows),
        "linux_media_io":cfg!(target_os = "linux"),
        "platform_features":{
            "media_import":cfg!(any(windows,target_os="linux")),
            "source_index":cfg!(any(windows,target_os="linux")),
            "image_thumbnails":cfg!(any(windows,target_os="linux")),
            "file_rename":cfg!(any(windows,target_os="linux")),
            "file_rename_scope":if cfg!(target_os="linux"){"owned_only_staged"}else if cfg!(windows){"native"}else{"disabled"},
            "recycle":cfg!(any(windows,target_os="linux")),
            "recycle_scope":if cfg!(target_os="linux"){"owned_same_filesystem_home_trash_staged"}else if cfg!(windows){"native"}else{"disabled"},
            "native_clipboard":cfg!(windows)||cfg!(target_os="linux"),
            "linux_clipboard_tools":{ "wl_clipboard_present":cfg!(target_os="linux")&&Path::new("/usr/bin/wl-copy").is_file()&&Path::new("/usr/bin/wl-paste").is_file(), "xclip_present":cfg!(target_os="linux")&&Path::new("/usr/bin/xclip").is_file() },
            "snapshot_restore":cfg!(any(windows,target_os="linux")),
        },
        "codecs":{
            "probe":"file_presence_only",
            "windows_wic_validation_formats":if cfg!(windows) { &["jpeg","png","webp","gif"][..] } else { &[][..] },
            "linux_image_validation_formats":if cfg!(target_os="linux") { &["jpeg","png","webp","gif"][..] } else { &[][..] },
            "desktop_preview_routes":["jpeg","png","webp","gif","mp4","webm"],
            "quick_video_header_formats":["mp4","webm"],
            "ffmpeg":{
                "exe_present":ffmpeg,
                "required_for":["full_video_validation","standalone_cli_video_import","source_video_scan"],
            },
            "heif_import":{
                "heif_dll_present":heif,
                "libde265_dll_present":de265,
                "decoder_files_present":heif && de265,
                "desktop_preview_supported":false,
            },
        },
    });
    let text = format!(
        "RefShelf {} on {}/{}\n\
         Decoder probe: sibling file presence only; no decoding or playback tested.\n\
         FFmpeg executable present for full video validation: {ffmpeg}\n\
         HEIC/HEIF import decoder files both present: {}\n\
         HEIC/HEIF desktop previews: not supported\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        heif && de265
    );
    super::items::emit(machine, result, &text, ExitCode::SUCCESS)
}
