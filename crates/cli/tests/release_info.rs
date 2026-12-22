use serde_json::{Value, json};
use std::{path::Path, process::Command};

fn output(exe: &Path, args: &[&str]) -> String {
    let output = Command::new(exe).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn version_aliases_and_independent_catalog_versions() {
    let exe = Path::new(env!("CARGO_BIN_EXE_refshelf"));
    for alias in ["--version", "-V"] {
        assert_eq!(output(exe, &[alias]).trim_end(), "refshelf 0.1.0-alpha.1");
    }
    let machine: Value = serde_json::from_str(&output(exe, &["--version", "--json"])).unwrap();
    assert_eq!(
        machine,
        json!({
            "name":"refshelf",
            "version":"0.1.0-alpha.1",
            "api_version":1,
            "format_version":1,
            "catalog_schema_version":6,
        })
    );
}

#[cfg(windows)]
#[test]
fn codec_status_is_file_presence_not_execution_or_a_decode_claim() {
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("refshelf.exe");
    fs::copy(env!("CARGO_BIN_EXE_refshelf"), &exe).unwrap();
    let read =
        || -> Value { serde_json::from_str(&output(&exe, &["capabilities", "--json"])).unwrap() };
    let clean = read();
    assert_eq!(clean["os"], "windows");
    assert_eq!(clean["codecs"]["probe"], "file_presence_only");
    assert_eq!(clean["codecs"]["ffmpeg"]["exe_present"], false);
    assert_eq!(clean["codecs"]["heif_import"]["heif_dll_present"], false);
    assert_eq!(
        clean["codecs"]["heif_import"]["libde265_dll_present"],
        false
    );
    assert_eq!(
        clean["codecs"]["heif_import"]["decoder_files_present"],
        false
    );
    assert_eq!(
        clean["codecs"]["heif_import"]["desktop_preview_supported"],
        false
    );

    // Non-executable stand-ins must be reported only as present, never probed.
    fs::write(dir.path().join("ffmpeg.exe"), b"never execute").unwrap();
    fs::write(dir.path().join("heif.dll"), b"never load").unwrap();
    let incomplete = read();
    assert_eq!(incomplete["codecs"]["ffmpeg"]["exe_present"], true);
    assert_eq!(
        incomplete["codecs"]["heif_import"]["heif_dll_present"],
        true
    );
    assert_eq!(
        incomplete["codecs"]["heif_import"]["decoder_files_present"],
        false
    );
    fs::write(dir.path().join("libde265.dll"), b"never load").unwrap();
    let present = read();
    assert_eq!(present["codecs"]["probe"], "file_presence_only");
    assert_eq!(
        present["codecs"]["heif_import"]["decoder_files_present"],
        true
    );
    assert_eq!(
        present["codecs"]["heif_import"]["desktop_preview_supported"],
        false
    );
}
