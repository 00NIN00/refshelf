//! Windows exchange runs on a dedicated, one-command STA helper process.
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::{Read, Write},
    os::windows::ffi::OsStrExt,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*},
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
            Shell::{SHCreateDataObject, SHDoDragDrop},
        },
    },
    core::PCWSTR,
};
#[path = "exchange-pixels.rs"]
mod pixels;
#[path = "thumbnail.rs"]
mod thumbnail;
pub use thumbnail::render as thumbnail_png;
type R<T> = Result<T, Box<dyn std::error::Error>>;
const MAX_FILES: usize = 512;
const MAX_FILE: usize = 256 * 1024 * 1024;
const MAX_BATCH: usize = 1024 * 1024 * 1024;
const MAX_PIXELS: usize = 64 * 1024 * 1024;
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn shell_path(p: &Path) -> R<PathBuf> {
    let s = p.to_str().ok_or("Unsupported path encoding")?;
    let s = s.strip_prefix(r"\\?\").unwrap_or(s);
    let b = s.as_bytes();
    if b.len() < 3
        || !b[0].is_ascii_alphabetic()
        || b[1] != b':'
        || b[2] != b'\\'
        || s[2..].contains([':', '\0'])
        || s.split('\\').any(|c| c == ".." || c == ".")
    {
        return Err("Expected absolute local drive path".into());
    }
    Ok(s.into())
}
fn object_path(v: &Value, key: &str) -> R<PathBuf> {
    shell_path(Path::new(v[key].as_str().ok_or("Missing path")?))
}
fn reg(name: &str) -> R<u16> {
    let w: Vec<_> = name.encode_utf16().chain([0]).collect();
    let n = unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) };
    if n == 0 {
        return Err("Clipboard format registration failed".into());
    }
    Ok(n as u16)
}
fn format(id: u16, index: i32, medium: u32) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: index,
        tymed: medium,
        ..Default::default()
    }
}
struct Medium(STGMEDIUM);
impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}
fn get(o: &IDataObject, id: u16, index: i32, medium: u32) -> R<Medium> {
    Ok(Medium(unsafe { o.GetData(&format(id, index, medium)) }?))
}
fn offers(o: &IDataObject, id: u16) -> bool {
    unsafe {
        o.QueryGetData(&format(id, -1, TYMED_HGLOBAL.0 as u32))
            .is_ok()
    }
}
fn with_bytes<T>(m: &Medium, limit: usize, apply: impl FnOnce(&[u8]) -> R<T>) -> R<T> {
    unsafe {
        if m.0.tymed != TYMED_HGLOBAL.0 as u32 {
            return Err("Unexpected clipboard medium".into());
        }
        let h = m.0.u.hGlobal;
        let size = GlobalSize(h);
        if size == 0 || size > limit {
            return Err("Invalid or oversized clipboard block".into());
        }
        let ptr = GlobalLock(h);
        if ptr.is_null() {
            return Err("Clipboard memory unavailable".into());
        }
        struct Unlock(HGLOBAL);
        impl Drop for Unlock {
            fn drop(&mut self) {
                unsafe {
                    let _ = GlobalUnlock(self.0);
                }
            }
        }
        let _u = Unlock(h);
        apply(std::slice::from_raw_parts(ptr.cast(), size))
    }
}
fn put(o: &IDataObject, id: u16, data: &[u8]) -> R<()> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let p = GlobalLock(h);
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return Err("Clipboard allocation failed".into());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
        let _ = GlobalUnlock(h);
        let mut m = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: h },
            ..Default::default()
        };
        if let Err(e) = o.SetData(&format(id, -1, TYMED_HGLOBAL.0 as u32), &m, true) {
            ReleaseStgMedium(&mut m);
            return Err(e.into());
        };
        Ok(())
    }
}
fn supported(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "jfif" | "png" | "webp" | "gif" | "heic" | "heif" | "mp4" | "webm"
            )
        })
}
fn name_for(p: &Path) -> R<&str> {
    let n = p
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| supported(n))
        .ok_or("Unsupported media filename")?;
    Ok(n)
}
fn outgoing(req: &Value) -> R<Vec<PathBuf>> {
    let a = req["paths"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= MAX_FILES)
        .ok_or("Invalid file count")?;
    a.iter()
        .map(|v| {
            let p = shell_path(Path::new(v.as_str().ok_or("Invalid path")?))?;
            name_for(&p)?;
            if !p.is_file() {
                return Err("Selected file is unavailable".into());
            }
            Ok(p)
        })
        .collect()
}
fn drop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    b[..4].copy_from_slice(&20u32.to_le_bytes());
    b[16] = 1;
    for p in paths {
        for w in wide(p) {
            b.extend_from_slice(&w.to_le_bytes())
        }
    }
    b.extend_from_slice(&[0, 0]);
    b
}
fn pick_file(path: PathBuf) -> R<Value> {
    let path = shell_path(&path)?;
    let name = name_for(&path)?;
    if !path.is_file() {
        return Err("Selected file is unavailable".into());
    }
    Ok(json!({"path":path,"name":name,"kind":"file"}))
}
fn wide_names(b: &[u8], multiple: bool) -> R<Vec<PathBuf>> {
    let mut names = vec![];
    let mut cur = vec![];
    for w in b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
    {
        if w == 0 {
            if cur.is_empty() {
                return Ok(names);
            }
            names.push(PathBuf::from(OsString::from_wide(&cur)));
            if names.len() > MAX_FILES {
                return Err("Too many files".into());
            }
            if !multiple {
                return Ok(names);
            }
            cur.clear()
        } else {
            if cur.len() >= 32767 {
                return Err("Path is too long".into());
            }
            cur.push(w)
        }
    }
    Err("Unterminated file list".into())
}
fn imported_files(o: &IDataObject, id: u16) -> R<Value> {
    let paths = with_bytes(
        &get(o, id, -1, TYMED_HGLOBAL.0 as u32)?,
        4 * 1024 * 1024,
        |b| {
            if id == CF_HDROP.0 {
                if b.len() < 20 || b[16..20] == [0; 4] {
                    return Err("Expected a Unicode DROPFILES list".into());
                }
                let off = u32::from_le_bytes(b[0..4].try_into()?) as usize;
                if off < 20 || !off.is_multiple_of(2) {
                    return Err("Invalid file list offset".into());
                }
                wide_names(b.get(off..).ok_or("Truncated file list")?, true)
            } else {
                wide_names(b, false)
            }
        },
    )?;
    let mut picks = vec![];
    let mut failed = vec![];
    for p in paths {
        match pick_file(p.clone()) {
            Ok(v) => picks.push(v),
            Err(e) => failed
                .push(json!({"name":p.file_name().unwrap_or_default().to_string_lossy(),"message":e.to_string()})),
        }
    }
    Ok(json!({"picks":picks,"failed":failed}))
}
fn new_stage(dir: &Path, suffix: &str) -> R<tempfile::NamedTempFile> {
    Ok(tempfile::Builder::new()
        .prefix("media-")
        .suffix(suffix)
        .tempfile_in(dir)?)
}
fn capture_virtual(o: &IDataObject, dir: &Path, grp: u16) -> R<Value> {
    let entries = with_bytes(
        &get(o, grp, -1, TYMED_HGLOBAL.0 as u32)?,
        4 + MAX_FILES * 592,
        |b| {
            let n =
                u32::from_le_bytes(b.get(..4).ok_or("Invalid file group")?.try_into()?) as usize;
            if n == 0 || n > MAX_FILES || b.len() < 4 + n * 592 {
                return Err("Invalid virtual file count".into());
            }
            let mut v = vec![];
            for d in b[4..4 + n * 592].as_chunks::<592>().0 {
                let flags = u32::from_le_bytes(d[0..4].try_into()?);
                let size = (u64::from(u32::from_le_bytes(d[64..68].try_into()?)) << 32)
                    | u64::from(u32::from_le_bytes(d[68..72].try_into()?));
                let words: Vec<_> = d[72..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| u16::from_le_bytes([p[0], p[1]]))
                    .take_while(|w| *w != 0)
                    .collect();
                v.push((
                    String::from_utf16(&words).unwrap_or_default(),
                    (flags & 0x40 != 0).then_some(size),
                    flags & 4 != 0 && u32::from_le_bytes(d[36..40].try_into()?) & 0x10 != 0,
                ))
            }
            Ok(v)
        },
    )?;
    let content = reg("FileContents")?;
    let mut picks = vec![];
    let mut failed = vec![];
    let mut left = MAX_BATCH;
    for (i, (name, declared, is_dir)) in entries.into_iter().enumerate() {
        let result = (|| -> R<Value> {
            if is_dir || name.contains(['\\', '/', ':', '\0']) || !supported(&name) {
                return Err("Unsupported virtual filename or directory".into());
            }
            let limit = left.min(MAX_FILE);
            if limit == 0 {
                return Err("Batch staging limit reached".into());
            }
            if declared.is_some_and(|x| x > limit as u64) {
                return Err("Virtual file exceeds staging limit".into());
            }
            let m = get(
                o,
                content,
                i as i32,
                (TYMED_HGLOBAL.0 | TYMED_ISTREAM.0) as u32,
            )?;
            let mut f = new_stage(
                dir,
                &format!(
                    ".{}",
                    Path::new(&name)
                        .extension()
                        .and_then(|s| s.to_str())
                        .ok_or("Invalid file extension")?
                ),
            )?;
            let count = if m.0.tymed == TYMED_ISTREAM.0 as u32 {
                let stream = unsafe { m.0.u.pstm.as_ref() }.ok_or("Missing virtual stream")?;
                let mut count = 0usize;
                let mut buf = [0u8; 32768];
                loop {
                    let mut n = 0;
                    unsafe {
                        stream
                            .Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut n))
                            .ok()?
                    };
                    if n == 0 {
                        break;
                    }
                    if n as usize > buf.len() || count + n as usize > limit {
                        return Err("Virtual stream exceeds staging limit".into());
                    }
                    count += n as usize;
                    left -= n as usize;
                    f.write_all(&buf[..n as usize])?
                }
                count
            } else {
                with_bytes(&m, limit, |b| {
                    let n = declared.map_or(b.len(), |n| n as usize);
                    let data = b.get(..n).ok_or("Truncated virtual file")?;
                    left -= n;
                    f.write_all(data)?;
                    Ok(n)
                })?
            };
            if count == 0 || declared.is_some_and(|n| n != count as u64) {
                return Err("Incomplete virtual file".into());
            }
            let (_, p) = f.keep()?;

            Ok(json!({"path":p,"name":name,"kind":"virtual"}))
        })();
        match result {
            Ok(p) => picks.push(p),
            Err(e) => failed.push(json!({"name":name,"message":e.to_string()})),
        }
    }
    Ok(json!({"picks":picks,"failed":failed}))
}
fn paste(dir: &Path) -> R<Value> {
    if !dir.is_dir() || dir.read_dir()?.next().is_some() || shell_path(&dir.canonicalize()?)? != dir
    {
        return Err("Expected an empty private, non-redirected staging directory".into());
    }
    let o = unsafe { OleGetClipboard()? };
    if offers(&o, CF_HDROP.0) {
        return imported_files(&o, CF_HDROP.0);
    }
    let name = reg("FileNameW")?;
    if offers(&o, name) {
        return imported_files(&o, name);
    }
    let grp = reg("FileGroupDescriptorW")?;
    if offers(&o, grp) {
        return capture_virtual(&o, dir, grp);
    }
    pixels::paste(&o, dir)
}
fn drag_outcome(left_down: bool, start: impl FnOnce() -> R<DROPEFFECT>) -> R<Value> {
    if !left_down {
        return Ok(json!({"effect":"not-started"}));
    }
    let effect = start()?;
    Ok(json!({"effect":if effect==DROPEFFECT_COPY{"copy"}else{"none"}}))
}

fn run_inner(op: &str, req: &Value) -> R<Value> {
    unsafe { OleInitialize(None)? };
    struct Apt;
    impl Drop for Apt {
        fn drop(&mut self) {
            unsafe { OleUninitialize() }
        }
    }
    let _apt = Apt;
    if op == "paste" {
        return paste(&object_path(req, "directory")?);
    }
    let o: IDataObject = unsafe { SHCreateDataObject(None, None, None)? };
    let n = match op {
        "copy-files" | "drag-files" => {
            let paths = outgoing(req)?;
            put(&o, CF_HDROP.0, &drop_bytes(&paths))?;
            if paths.len() == 1 {
                let b: Vec<_> = wide(&paths[0])
                    .into_iter()
                    .flat_map(u16::to_le_bytes)
                    .collect();
                put(&o, reg("FileNameW")?, &b)?
            }
            put(&o, reg("Preferred DropEffect")?, &1u32.to_le_bytes())?;
            paths.len()
        }
        "copy-pixels" => {
            pixels::copy(&o, &object_path(req, "path")?)?;
            1
        }
        _ => return Err("Unknown exchange operation".into()),
    };
    if op == "drag-files" {
        let left_down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        return drag_outcome(left_down, || {
            Ok(unsafe { SHDoDragDrop(None, &o, None, DROPEFFECT_COPY)? })
        });
    }
    unsafe {
        OleSetClipboard(&o)?;
        OleFlushClipboard()?
    };
    Ok(json!({"copied":n}))
}
pub fn run(op: &str, input: &Value) -> Result<Value, String> {
    run_inner(op, input).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_not_started_is_distinct_from_cancel_and_copy() -> R<()> {
        assert_eq!(
            drag_outcome(false, || panic!("no OLE call without held button"))?["effect"],
            "not-started"
        );
        assert_eq!(
            drag_outcome(true, || Ok(DROPEFFECT_NONE))?["effect"],
            "none"
        );
        assert_eq!(
            drag_outcome(true, || Ok(DROPEFFECT_COPY))?["effect"],
            "copy"
        );
        Ok(())
    }
    #[test]
    fn in_memory_shell_data_object_preserves_originals_and_virtual_bytes() -> R<()> {
        unsafe {
            OleInitialize(None)?;
        }
        let dir = tempfile::tempdir()?;
        let root = shell_path(&dir.path().canonicalize()?)?;
        let file = root.join("Школа λ.gif");
        std::fs::write(&file, b"GIF89a-test-original")?;
        let object: IDataObject = unsafe { SHCreateDataObject(None, None, None)? };
        put(
            &object,
            CF_HDROP.0,
            &drop_bytes(std::slice::from_ref(&file)),
        )?;
        let picked = imported_files(&object, CF_HDROP.0)?;
        assert_eq!(picked["picks"][0]["name"], "Школа λ.gif");
        assert_eq!(std::fs::read(&file)?, b"GIF89a-test-original");
        let o: IDataObject = unsafe { SHCreateDataObject(None, None, None)? };
        let name = reg("FileGroupDescriptorW")?;
        let mut desc = vec![0; 4 + 592];
        desc[..4].copy_from_slice(&1u32.to_le_bytes());
        desc[4..8].copy_from_slice(&0x40u32.to_le_bytes());
        let data = b"synthetic-original-file";
        desc[72..76].copy_from_slice(&(data.len() as u32).to_le_bytes());
        let words: Vec<_> = "виртуальное.webp"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        desc[76..76 + words.len()].copy_from_slice(&words);
        put(&o, name, &desc)?;
        let fc = reg("FileContents")?;
        let m = unsafe { GlobalAlloc(GMEM_MOVEABLE, data.len())? };
        unsafe {
            let ptr = GlobalLock(m);
            assert!(!ptr.is_null());
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
            let _ = GlobalUnlock(m);
            o.SetData(
                &format(fc, 0, TYMED_HGLOBAL.0 as u32),
                &STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: m },
                    ..Default::default()
                },
                true,
            )?
        }
        let result = capture_virtual(&o, &root, name)?;
        assert_eq!(result["picks"][0]["name"], "виртуальное.webp");
        assert_eq!(
            std::fs::read(
                result["picks"][0]["path"]
                    .as_str()
                    .ok_or("missing staged virtual file")?
            )?,
            data
        );
        drop(object);
        drop(o);
        unsafe { OleUninitialize() };
        Ok(())
    }
}

#[cfg(test)]
mod station_tests {
    use super::*;
    #[test]
    fn private_station_file_clipboard_roundtrip() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "exchange_native::station_tests::private_station_child",
                "--ignored",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
    }
    #[test]
    #[ignore = "launched as a fresh private-station subprocess by the roundtrip"]
    fn private_station_child() -> R<()> {
        use windows::{Win32::System::StationsAndDesktops::*, core::w};
        // Every clipboard operation happens only AFTER these fallible calls succeed.
        unsafe {
            let station = CreateWindowStationW(
                PCWSTR::null(),
                0,
                windows::Win32::UI::WindowsAndMessaging::WINSTA_ALL_ACCESS as u32,
                None,
            )?;
            SetProcessWindowStation(station)?;
            let desktop = CreateDesktopW(
                w!("Default"),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                DESKTOP_CREATEWINDOW.0 | DESKTOP_READOBJECTS.0 | DESKTOP_WRITEOBJECTS.0,
                None,
            )?;
            SetThreadDesktop(desktop)?;
        }
        let tmp = tempfile::tempdir()?;
        let root = shell_path(&tmp.path().canonicalize()?)?;
        let source = root.join("клип 🌱.gif");
        let second = root.join("музыка.mp4");
        std::fs::write(&source, b"GIF89atest")?;
        std::fs::write(&second, b"synthetic-video")?;
        let stage = root.join("stage");
        std::fs::create_dir(&stage)?;
        let result = run("copy-files", &json!({"paths":[source,second]}))?;
        assert_eq!(result["copied"], 2);
        let got = run("paste", &json!({"directory":stage}))?;
        assert_eq!(got["picks"][0]["path"], json!(source));
        assert_eq!(got["picks"][1]["path"], json!(second));
        assert_eq!(
            std::fs::read(got["picks"][1]["path"].as_str().ok_or("no path")?)?,
            b"synthetic-video"
        );
        pixels::station_roundtrip(&root, &stage)?;
        Ok(())
    }
}
