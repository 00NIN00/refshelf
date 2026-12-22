//! A single disposable Windows STA obtains a shell thumbnail, never a generic icon.
//! No clipboard calls, original-byte fallback, or persistent output file.
use super::{R, name_for, object_path, wide};
use serde_json::Value;
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::{Gdi::*, Imaging::*},
        System::{Com::*, Ole::*},
        UI::Shell::*,
    },
    core::PCWSTR,
};

pub fn render(request: &Value) -> Result<Vec<u8>, String> {
    inner(request).map_err(|e| e.to_string())
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { OleUninitialize() }
    }
}
struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

fn inner(request: &Value) -> R<Vec<u8>> {
    let path = object_path(request, "path")?;
    name_for(&path)?;
    let size = request["size"].as_u64().ok_or("Missing thumbnail size")?;
    if !matches!(size, 128 | 256 | 512) {
        return Err("Invalid thumbnail size".into());
    }
    // Guard the file and every ancestor against redirection or replacement
    // while the shell provider opens its own read handle.
    let _parents = crate::identity::directories(path.parent().ok_or("Missing parent")?)?;
    let _file = crate::identity::open(&path)?;
    unsafe {
        OleInitialize(None)?;
        let _apartment = Apartment;
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide(&path).as_ptr()), None)?;
        let bm = Bitmap(item.GetImage(
            SIZE {
                cx: size as i32,
                cy: size as i32,
            },
            SIIGBF_THUMBNAILONLY,
        )?);
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let source =
            wic.CreateBitmapFromHBITMAP(bm.0, HPALETTE::default(), WICBitmapUsePremultipliedAlpha)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        if width == 0 || height == 0 || width.max(height) > size as u32 {
            return Err("Unbounded shell thumbnail".into());
        }
        let stream = SHCreateMemStream(None).ok_or("Cannot allocate thumbnail stream")?;
        {
            let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let (mut frame, mut options) = (None, None);
            encoder.CreateNewFrame(&mut frame, &mut options)?;
            let frame = frame.ok_or("Cannot create thumbnail frame")?;
            frame.Initialize(options.as_ref())?;
            frame.SetSize(width, height)?;
            let mut format = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut format)?;
            frame.WriteSource(&source, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
        }
        let mut length = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
        if !(8..=1_153_433).contains(&length) {
            return Err("Invalid encoded thumbnail size".into());
        }
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; length as usize];
        let mut n = 0;
        stream
            .Read(bytes.as_mut_ptr().cast(), length as u32, Some(&mut n))
            .ok()?;
        if u64::from(n) != length || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("Incomplete thumbnail".into());
        }
        Ok(bytes)
    }
}
