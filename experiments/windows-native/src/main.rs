use refshelf_windows_probe::{drop_files_bytes, require_sandbox, shell_parsing_name};
use serde_json::{Value, json};
use std::{io::Write, path::Path, ptr};
use windows::{
    Win32::{
        Foundation::{GENERIC_READ, GlobalFree, HANDLE, HGLOBAL, HWND},
        Graphics::{Gdi::*, Imaging::*},
        System::{Com::*, DataExchange::*, Memory::*, Ole::*, StationsAndDesktops::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

mod heif;

type ProbeResult<T> = Result<T, Box<dyn std::error::Error>>;

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn result(
    capability: &str,
    source: &str,
    target: &str,
    media: &str,
    value: ProbeResult<Value>,
) -> Value {
    match value {
        Ok(detail) => {
            json!({"capability":capability,"source":source,"target":target,"media_type":media,"status":"passed","limitation":null,"detail":detail})
        }
        Err(error) => {
            json!({"capability":capability,"source":source,"target":target,"media_type":media,"status":"failed","limitation":error.to_string()})
        }
    }
}

fn decode(path: &Path) -> ProbeResult<Value> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(wide(path).as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        )?;
        let count = decoder.GetFrameCount()?;
        let mut frames = Vec::new();
        for index in 0..count {
            let frame = decoder.GetFrame(index)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height)?;
            let size = width
                .checked_mul(height)
                .and_then(|v| v.checked_mul(4))
                .filter(|n| *n <= 64 * 1024 * 1024)
                .ok_or("Probe frame exceeds 64 MiB")?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let mut pixels = vec![0; size as usize];
            converter.CopyPixels(ptr::null(), width * 4, &mut pixels)?;
            frames.push(json!({"width":width,"height":height,"decoded_bytes":pixels.len()}));
        }
        Ok(json!({"decoded_frames":count,"frames":frames}))
    }
}

struct ClipboardOpen;
impl ClipboardOpen {
    fn new(window: HWND) -> ProbeResult<Self> {
        unsafe {
            OpenClipboard(Some(window))?;
        }
        Ok(Self)
    }
}
impl Drop for ClipboardOpen {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

unsafe fn set_global(format: u32, bytes: &[u8]) -> ProbeResult<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let data = GlobalLock(memory);
        if data.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("GlobalLock failed".into());
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len());
        let _ = GlobalUnlock(memory);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(e.into());
        }
        Ok(())
    }
}

fn clipboard(root: &Path) -> ProbeResult<Value> {
    let root = std::path::PathBuf::from(shell_parsing_name(&require_sandbox(root)?)?);
    let paths = [root.join("референс 🦉.gif"), root.join("video.mp4")];
    let originals: Vec<_> = paths.iter().map(std::fs::read).collect::<Result<_, _>>()?;
    let data = drop_files_bytes(&paths)?;
    unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("RefShelf P01 clipboard owner"),
            WINDOW_STYLE(0),
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )?;
        let outcome = (|| -> ProbeResult<Value> {
            {
                let _open = ClipboardOpen::new(window)?;
                EmptyClipboard()?;
                set_global(CF_HDROP.0 as u32, &data)?;
                let handle = GetClipboardData(CF_HDROP.0 as u32)?;
                let drop = HDROP(handle.0);
                let count = DragQueryFileW(drop, u32::MAX, None);
                if count != paths.len() as u32 {
                    return Err("CF_HDROP file count mismatch".into());
                }
                for (index, expected) in paths.iter().enumerate() {
                    let length = DragQueryFileW(drop, index as u32, None);
                    let mut name = vec![0; length as usize + 1];
                    DragQueryFileW(drop, index as u32, Some(&mut name));
                    let received = String::from_utf16(&name[..length as usize])?;
                    if Path::new(&received) != expected {
                        return Err("CF_HDROP Unicode path mismatch".into());
                    }
                    if std::fs::read(expected)? != originals[index] {
                        return Err("Original bytes changed".into());
                    }
                }
            }
            let mut dib = vec![0u8; 40 + 16];
            dib[..4].copy_from_slice(&40u32.to_le_bytes());
            dib[4..8].copy_from_slice(&2i32.to_le_bytes());
            dib[8..12].copy_from_slice(&2i32.to_le_bytes());
            dib[12..14].copy_from_slice(&1u16.to_le_bytes());
            dib[14..16].copy_from_slice(&32u16.to_le_bytes());
            dib[20..24].copy_from_slice(&16u32.to_le_bytes());
            // Bottom-up BGRA: blue/white on bottom, red/green on top.
            dib[40..]
                .copy_from_slice(&[255, 0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0]);
            {
                let _open = ClipboardOpen::new(window)?;
                EmptyClipboard()?;
                set_global(CF_DIB.0 as u32, &dib)?;
                let handle = GetClipboardData(CF_DIB.0 as u32)?;
                let memory = HGLOBAL(handle.0);
                if GlobalSize(memory) < dib.len() {
                    return Err("Truncated DIB".into());
                }
                let bytes = GlobalLock(memory);
                if bytes.is_null() {
                    return Err("Cannot read DIB".into());
                }
                let equal = std::slice::from_raw_parts(bytes.cast::<u8>(), dib.len()) == dib;
                let _ = GlobalUnlock(memory);
                if !equal {
                    return Err("Pixel payload changed".into());
                }
            }
            {
                let _open = ClipboardOpen::new(window)?;
                // Ask Windows to synthesize CF_BITMAP; verify real GDI pixels, not just our byte buffer.
                let bitmap = GetClipboardData(CF_BITMAP.0 as u32)?;
                let dc = CreateCompatibleDC(None);
                if dc.is_invalid() {
                    return Err("Cannot create bitmap DC".into());
                }
                let old = SelectObject(dc, HGDIOBJ(bitmap.0));
                let (red, green) = (GetPixel(dc, 0, 0).0, GetPixel(dc, 1, 0).0);
                SelectObject(dc, old);
                let _ = DeleteDC(dc);
                if red != 0xff || green != 0xff00 {
                    return Err("Synthesized bitmap pixel mismatch".into());
                }
            }
            Ok(
                json!({"files":paths.len(),"original_bytes":originals.iter().map(Vec::len).sum::<usize>(),"unicode_paths":true,"pixels":"Windows synthesized CF_BITMAP and GDI verified red/green pixels","isolation":"private window station; external recipient compatibility not tested"}),
            )
        })();
        let _ = DestroyWindow(window);
        outcome
    }
}

fn recycle(root: &Path) -> ProbeResult<Value> {
    let root = require_sandbox(root)?;
    let path = root.join(format!("refshelf-p01-recycle-{}.txt", std::process::id()));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?
        .write_all(b"Disposable RefShelf P01 recycle test\n")?;
    unsafe {
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Create IFileOperation: {e}"))?;
        operation
            .SetOperationFlags(
                FOF_ALLOWUNDO
                    | FOFX_RECYCLEONDELETE
                    | FOFX_EARLYFAILURE
                    | FOF_NOERRORUI
                    | FOF_SILENT
                    | FOF_WANTNUKEWARNING,
            )
            .map_err(|e| format!("SetOperationFlags: {e}"))?;
        let shell_name = shell_parsing_name(&path)?;
        let item: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(wide(Path::new(&shell_name)).as_ptr()), None)
                .map_err(|e| format!("Parse shell path: {e}"))?;
        operation
            .DeleteItem(&item, None)
            .map_err(|e| format!("Queue recycle: {e}"))?;
        operation
            .PerformOperations()
            .map_err(|e| format!("Perform recycle: {e}"))?;
        if operation.GetAnyOperationsAborted()?.as_bool() || path.exists() {
            return Err("Recycle operation aborted or file remains".into());
        }
        Ok(
            json!({"file_name":path.file_name().unwrap().to_string_lossy(),"original_removed":true,"verification":"Runner must locate this exact item in system Recycle Bin; absence alone is insufficient"}),
        )
    }
}

fn main() -> ProbeResult<()> {
    let mut args = std::env::args_os().skip(1);
    let command = args
        .next()
        .ok_or("Usage: probe decode FILE | clipboard SANDBOX | recycle SANDBOX")?;
    let path = args.next().ok_or("Path required")?;
    // Keep automated clipboard writes off the user's interactive window station.
    // Handles are intentionally process-scoped and released when this probe exits.
    if command == "clipboard" {
        unsafe {
            let station = CreateWindowStationW(PCWSTR::null(), 0, WINSTA_ALL_ACCESS as u32, None)?;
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
    }
    unsafe {
        OleInitialize(None)?;
    }
    let path = Path::new(&path);
    let output = match command.to_str() {
        Some("decode") => result(
            "decode",
            &path.file_name().unwrap_or_default().to_string_lossy(),
            "Windows WIC",
            &path.extension().unwrap_or_default().to_string_lossy(),
            decode(path),
        ),
        Some("clipboard") => result(
            "clipboard-roundtrip",
            "disposable GIF/MP4 and generated pixels",
            "Win32 and Windows GDI",
            "mixed",
            clipboard(path),
        ),
        Some("recycle") => result(
            "recycle-request",
            "disposable sentinel",
            "IFileOperation",
            "text",
            recycle(path),
        ),
        Some("heic-dll") => result(
            "decode",
            "HEIC fixture",
            "Rust C ABI / libheif",
            "heic",
            heif::decode(
                path,
                Path::new(&args.next().ok_or("Explicit trusted DLL path required")?),
            ),
        ),
        _ => return Err("Unknown probe command".into()),
    };
    unsafe {
        OleUninitialize();
    }
    println!("{}", serde_json::to_string(&output)?);
    if output["status"] != "passed" {
        std::process::exit(1);
    }
    Ok(())
}
