//! Native clipboard MIME transport using distribution-installed wl-clipboard
//! or xclip. No shell, no remote URIs, no fallback between Wayland and X11.
//! External application interoperability is verified by the separate P11 gate.
use crate::identity;
use serde_json::{Value, json};
use std::{
    env,
    io::{Cursor, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MAX_LIST: usize = 1024 * 1024;
const MAX_FILE: usize = 256 * 1024 * 1024;
const MAX_FILES: usize = 512;
const MAX_PIXELS: u64 = 64 * 1024 * 1024;
const URI_MIME: &str = "text/uri-list";
const GNOME_MIME: &str = "x-special/gnome-copied-files";

fn percent_encode(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}
fn file_uri(path: &Path) -> Result<String, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("Expected absolute regular file path".into());
    }
    let s = path.to_str().ok_or("Unsupported path encoding")?;
    if s.contains('\0') {
        return Err("Invalid path".into());
    }
    Ok(format!("file://{}", percent_encode(s)))
}
fn uri_path(uri: &str) -> Result<PathBuf, String> {
    // Require file:///...; no remote authority, query, fragments or bare URLs.
    let encoded = uri
        .strip_prefix("file://")
        .filter(|s| s.starts_with('/') && !s.starts_with("//"))
        .ok_or("Not a local file URI")?;
    if encoded.contains(['?', '#', '\0']) {
        return Err("Invalid file URI".into());
    }
    let mut bytes = Vec::new();
    let mut iter = encoded.bytes();
    while let Some(b) = iter.next() {
        if b == b'%' {
            let hex = |b: u8| {
                char::from(b)
                    .to_digit(16)
                    .map(|v| v as u8)
                    .ok_or("Malformed percent escape")
            };
            let a = hex(iter.next().ok_or("Malformed percent escape")?)?;
            let b = hex(iter.next().ok_or("Malformed percent escape")?)?;
            bytes.push(a * 16 + b);
        } else {
            bytes.push(b);
        }
    }
    let s = String::from_utf8(bytes).map_err(|_| "Unsupported UTF-8 path")?;
    let p = PathBuf::from(s);
    if p.as_os_str().as_encoded_bytes().contains(&0)
        || !p.is_absolute()
        || p.components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("Invalid decoded path".into());
    }
    Ok(p)
}
fn parse_list(data: &[u8], gnome: bool) -> Result<Vec<PathBuf>, String> {
    if data.len() > MAX_LIST {
        return Err("Clipboard file list too large".into());
    }
    let text = std::str::from_utf8(data).map_err(|_| "Clipboard file list is not UTF-8")?;
    let mut lines = text.lines();
    if gnome && !matches!(lines.next(), Some("copy" | "cut")) {
        return Err("Invalid file clipboard operation".into());
    }
    let mut paths = Vec::new();
    for line in lines.filter(|s| !s.is_empty() && !s.starts_with('#')) {
        if paths.len() >= MAX_FILES {
            return Err("Too many clipboard files".into());
        }
        let p = uri_path(line)?;
        if !paths.contains(&p) {
            paths.push(p);
        }
    }
    if paths.is_empty() {
        return Err("No local files in clipboard".into());
    }
    Ok(paths)
}
#[derive(Clone, Copy)]
enum Transport {
    Wayland,
    X11,
}
impl Transport {
    fn current() -> Result<Self, String> {
        let present = |name| env::var_os(name).is_some_and(|s| !s.is_empty());
        if present("WAYLAND_DISPLAY") {
            if Path::new("/usr/bin/wl-copy").is_file() && Path::new("/usr/bin/wl-paste").is_file() {
                Ok(Self::Wayland)
            } else {
                Err("Install wl-clipboard from your Linux distribution for native Wayland clipboard".into())
            }
        } else if present("DISPLAY") {
            if Path::new("/usr/bin/xclip").is_file() {
                Ok(Self::X11)
            } else {
                Err("Install xclip from your Linux distribution for the X11 clipboard".into())
            }
        } else {
            Err("No Linux desktop clipboard session available".into())
        }
    }
    fn copy(self, mime: &str, data: Vec<u8>) -> Result<(), String> {
        let mut cmd = match self {
            Self::Wayland => {
                let mut cmd = Command::new("/usr/bin/wl-copy");
                cmd.args(["--type", mime]);
                cmd
            }
            Self::X11 => {
                let mut cmd = Command::new("/usr/bin/xclip");
                cmd.args(["-selection", "clipboard", "-t", mime, "-i"]);
                cmd
            }
        };
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut input = child.stdin.take().ok_or("Clipboard input unavailable")?;
        let writer = thread::spawn(move || input.write_all(&data));
        let result = wait(&mut child);
        let write = writer.join().map_err(|_| "Clipboard writer failed")?;
        write.map_err(|e| e.to_string())?;
        result
    }
    fn read(self, mime: &str, limit: usize) -> Result<Vec<u8>, String> {
        let mut cmd = match self {
            Self::Wayland => {
                let mut cmd = Command::new("/usr/bin/wl-paste");
                if mime == "TARGETS" {
                    cmd.arg("--list-types");
                } else {
                    cmd.args(["--no-newline", "--type", mime]);
                }
                cmd
            }
            Self::X11 => {
                let mut cmd = Command::new("/usr/bin/xclip");
                cmd.args(["-selection", "clipboard", "-t", mime, "-o"]);
                cmd
            }
        };
        let mut child = cmd
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let output = child.stdout.take().ok_or("Clipboard output unavailable")?;
        let reader = thread::spawn(move || {
            let mut data = Vec::new();
            output.take((limit + 1) as u64).read_to_end(&mut data)?;
            Ok::<_, std::io::Error>(data)
        });
        let result = wait(&mut child);
        let data = reader
            .join()
            .map_err(|_| "Clipboard reader failed")?
            .map_err(|e| e.to_string())?;
        result?;
        if data.len() > limit {
            return Err("Clipboard data exceeds limit".into());
        }
        Ok(data)
    }
}
fn wait(child: &mut Child) -> Result<(), String> {
    let started = Instant::now();
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => return Err("Native clipboard request failed".into()),
            None if started.elapsed() >= Duration::from_secs(15) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Native clipboard timed out".into());
            }
            None => thread::sleep(Duration::from_millis(25)),
        }
    }
}
fn checked_png(path: &Path) -> Result<Vec<u8>, String> {
    // Raw-path helper is a trusted local-terminal operation, not a catalog export.
    // Read one bounded snapshot of the requested current file before decoding it.
    let mut file = identity::open(path).map_err(|e| e.to_string())?;
    let stamp = identity::stamp(&file).map_err(|e| e.to_string())?;
    if stamp.size > MAX_FILE as u64 {
        return Err("Clipboard file too large".into());
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(stamp.size + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != stamp.size {
        return Err("Clipboard image changed while reading".into());
    }
    identity::unchanged(path, &file, &stamp).map_err(|e| e.to_string())?;
    png_from_bytes(bytes)
}

/// Catalog clipboard pixels are decoded from immutable bytes obtained from the
/// already verified descriptor, not from its live path.
pub fn copy_export_pixels(file: &crate::ExportFile) -> Result<Value, String> {
    let png = png_from_bytes(file.pixel_bytes(MAX_FILE).map_err(|e| e.to_string())?)?;
    Transport::current()?.copy("image/png", png)?;
    Ok(json!({"copied":1}))
}

fn png_from_bytes(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    use image::{ImageDecoder, ImageFormat, ImageReader, Limits};
    if bytes.len() > MAX_FILE {
        return Err("Clipboard file too large".into());
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)
    ) {
        return Err("Only static images are eligible for clipboard pixels".into());
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 4);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err("Clipboard image exceeds pixel limit".into());
    }
    let image = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    // Bound encoded output during writing as well as decoded pixel memory.
    struct BoundedPng(Vec<u8>);
    impl Write for BoundedPng {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            if data.len() > MAX_FILE - self.0.len() {
                return Err(std::io::Error::other("Clipboard PNG too large"));
            }
            self.0.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut output = BoundedPng(Vec::new());
    image
        .write_with_encoder(image::codecs::png::PngEncoder::new(&mut output))
        .map_err(|e| e.to_string())?;
    Ok(output.0)
}
pub fn run(op: &str, request: &Value) -> Result<Value, String> {
    let t = Transport::current()?;
    match op {
        "copy-files" => {
            let paths = request["paths"]
                .as_array()
                .filter(|p| !p.is_empty() && p.len() <= MAX_FILES)
                .ok_or("Invalid selection")?;
            let mut list = String::new();
            for p in paths {
                let p = Path::new(p.as_str().ok_or("Missing path")?);
                identity::open(p).map_err(|e| e.to_string())?;
                list.push_str(&file_uri(p)?);
                list.push_str("\r\n");
                if list.len() > MAX_LIST {
                    return Err("Clipboard list too large".into());
                }
            }
            t.copy(URI_MIME, list.into_bytes())?;
            Ok(json!({"copied":paths.len()}))
        }
        "copy-pixels" => {
            let path = Path::new(request["path"].as_str().ok_or("Missing path")?);
            if !path.is_absolute() {
                return Err("Expected absolute image path".into());
            }
            t.copy("image/png", checked_png(path)?)?;
            Ok(json!({"copied":1}))
        }
        "paste" => {
            let directory = Path::new(
                request["directory"]
                    .as_str()
                    .ok_or("Missing staging directory")?,
            );
            if !directory.is_absolute() {
                return Err("Expected absolute staging directory".into());
            }
            identity::folder(directory).map_err(|e| e.to_string())?;
            let types = t.read("TARGETS", MAX_LIST)?;
            let types = std::str::from_utf8(&types).map_err(|_| "Invalid clipboard target list")?;
            let has = |target| types.lines().any(|s| s.trim() == target);
            if has(URI_MIME) || has(GNOME_MIME) {
                let mime = if has(URI_MIME) { URI_MIME } else { GNOME_MIME };
                let paths = parse_list(&t.read(mime, MAX_LIST)?, mime == GNOME_MIME)?;
                let (mut picks, mut failed) = (Vec::new(), Vec::new());
                for p in paths {
                    if identity::open(&p).is_ok() {
                        picks.push(json!({"path":p,"kind":"file"}));
                    } else {
                        failed.push(json!({"name":p.file_name().map(|n|n.to_string_lossy()),"code":"source_unavailable"}));
                    }
                }
                Ok(json!({"picks":picks,"failed":failed}))
            } else if has("image/png") {
                let data = t.read("image/png", MAX_FILE)?;
                if !data.starts_with(b"\x89PNG\r\n\x1a\n") || data.len() < 33 {
                    return Err("Clipboard PNG is invalid".into());
                }
                let width = u32::from_be_bytes(data[16..20].try_into().unwrap());
                let height = u32::from_be_bytes(data[20..24].try_into().unwrap());
                if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
                    return Err("Clipboard image exceeds pixel limit".into());
                }
                let path = directory.join("clipboard.png");
                let mut file =
                    refshelf_platform_linux::create_new(&path).map_err(|e| e.to_string())?;
                file.write_all(&data).map_err(|e| e.to_string())?;
                file.sync_all().map_err(|e| e.to_string())?;
                Ok(
                    json!({"picks":[{"path":path,"kind":"pixels","name":"clipboard.png"}],"failed":[]}),
                )
            } else {
                Ok(json!({"picks":[],"failed":[{"code":"unsupported_paste"}]}))
            }
        }
        _ => Err("Unsupported Linux native operation".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uri_list_roundtrip_unicode_and_no_remote_paths() {
        let path = Path::new("/home/test/Сова #%.png");
        let uri = file_uri(path).unwrap();
        assert!(uri.contains("%23%25"));
        assert_eq!(uri_path(&uri).unwrap(), path);
        assert!(uri_path("file://remote/etc/passwd").is_err());
        assert!(uri_path("https://example.com/image.png").is_err());
        assert!(uri_path("file:///tmp/%2e%2e/etc/passwd").is_err());
        assert!(uri_path("file:///tmp/%00.png").is_err());
        assert_eq!(
            parse_list(format!("cut\n{uri}\n{uri}\n").as_bytes(), true).unwrap(),
            [path]
        );
    }
}
