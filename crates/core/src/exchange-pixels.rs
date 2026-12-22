use super::*;
use windows::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Graphics::{Gdi::HPALETTE, Imaging::*},
};
use windows::core::Interface;
struct Frame {
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}
fn layout(w: u32, h: u32) -> R<usize> {
    let n = u64::from(w) * u64::from(h);
    if w == 0 || h == 0 || n > MAX_PIXELS as u64 / 4 {
        return Err("Raster exceeds pixel limit".into());
    }
    Ok(n as usize * 4)
}
fn wic() -> R<IWICImagingFactory> {
    Ok(unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? })
}
fn read_source(source: &IWICBitmapSource) -> R<Frame> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h)?;
        let mut bgra = vec![0; layout(w, h)?];
        let convert = wic()?.CreateFormatConverter()?;
        convert.Initialize(
            source,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        convert.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Frame { w, h, bgra })
    }
}
fn dib_v5(f: &Frame) -> Vec<u8> {
    let mut d = vec![0; 124];
    d[..4].copy_from_slice(&124u32.to_le_bytes());
    d[4..8].copy_from_slice(&(f.w as i32).to_le_bytes());
    d[8..12].copy_from_slice(&(-(f.h as i32)).to_le_bytes());
    d[12..14].copy_from_slice(&1u16.to_le_bytes());
    d[14..16].copy_from_slice(&32u16.to_le_bytes());
    d[16..20].copy_from_slice(&3u32.to_le_bytes());
    d[20..24].copy_from_slice(&(f.bgra.len() as u32).to_le_bytes());
    for (i, v) in [0xff0000u32, 0xff00, 0xff, 0xff000000, 0x73524742]
        .into_iter()
        .enumerate()
    {
        d[40 + i * 4..44 + i * 4].copy_from_slice(&v.to_le_bytes())
    }
    d.extend_from_slice(&f.bgra);
    d
}
pub(super) fn copy(o: &IDataObject, path: &Path) -> R<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "jpeg" | "jpg" | "jfif" | "png" | "webp" | "heic" | "heif"
    ) {
        return Err("Only an explicitly selected static picture can be copied as pixels".into());
    }
    if ext == "png" || ext == "webp" {
        reject_animation(path, &ext)?
    }
    let f = unsafe {
        let dec = wic()?.CreateDecoderFromFilename(
            PCWSTR(wide(path).as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        if dec.GetFrameCount()? != 1 {
            return Err("Animated or multi-frame image: copy original file instead".into());
        }
        read_source(&dec.GetFrame(0)?.cast()?)?
    };
    put(o, CF_DIBV5.0, &dib_v5(&f))
}
fn reject_animation(p: &Path, ext: &str) -> R<()> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(p)?;
    let size = f.metadata()?.len();
    let mut offset = if ext == "png" { 8 } else { 12 };
    for _ in 0..65536 {
        if offset + 8 > size {
            return Err("Cannot verify static image".into());
        }
        f.seek(SeekFrom::Start(offset))?;
        let mut hdr = [0; 8];
        f.read_exact(&mut hdr)?;
        let (ty, n) = if ext == "png" {
            (&hdr[4..], u32::from_be_bytes(hdr[..4].try_into()?) as u64)
        } else {
            (&hdr[..4], u32::from_le_bytes(hdr[4..].try_into()?) as u64)
        };
        if matches!(ty, b"acTL" | b"ANIM" | b"ANMF") {
            return Err("Animated picture: copy original file instead".into());
        }
        if ty == b"VP8X" {
            let mut flags = [0];
            f.read_exact(&mut flags)?;
            if flags[0] & 2 != 0 {
                return Err("Animated WebP: copy original file instead".into());
            }
        }
        if matches!(ty, b"IDAT" | b"VP8 " | b"VP8L") {
            return Ok(());
        }
        offset += 8 + n + if ext == "png" { 4 } else { n % 2 };
    }
    Err("Too many image header chunks".into())
}
fn from_dib(b: &[u8]) -> R<Frame> {
    if b.len() < 40 {
        return Err("Truncated DIB".into());
    }
    let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let header = u(0) as usize;
    let (w, h) = (u(4) as i32, u(8) as i32);
    let planes = u16::from_le_bytes(b[12..14].try_into()?);
    let bits = u16::from_le_bytes(b[14..16].try_into()?);
    if ![40, 52, 56, 108, 124].contains(&header)
        || header > b.len()
        || w <= 0
        || planes != 1
        || ![24, 32].contains(&bits)
        || ![0, 3].contains(&u(16))
        || u(32) != 0
    {
        return Err("Unsupported clipboard DIB layout".into());
    }
    let rows = h.unsigned_abs();
    let size = layout(w as u32, rows)?;
    let mut start = header;
    let mut alpha = false;
    if u(16) == 3 {
        if bits != 32 || b.len() < 52 || [u(40), u(44), u(48)] != [0xff0000, 0xff00, 0xff] {
            return Err("Unsupported clipboard channel masks".into());
        }
        if header == 40 {
            start += 12
        }
        if header >= 56 {
            alpha = u(52) == 0xff000000;
            if !alpha && u(52) != 0 {
                return Err("Unsupported alpha mask".into());
            }
        }
    }
    if header == 124 && (u(112) != 0 || u(116) != 0) {
        return Err("DIB color profiles are not supported".into());
    }
    let step = bits as usize / 8;
    let stride = (w as usize * step).next_multiple_of(4);
    let data = b
        .get(start..start + stride * rows as usize)
        .ok_or("Truncated DIB pixels")?;
    let mut bgra = Vec::with_capacity(size);
    for y in 0..rows as usize {
        let row = if h < 0 { y } else { rows as usize - y - 1 };
        for px in data[row * stride..row * stride + w as usize * step].chunks_exact(step) {
            bgra.extend_from_slice(&px[..3]);
            bgra.push(if alpha { px[3] } else { 255 })
        }
    }
    Ok(Frame {
        w: w as u32,
        h: rows,
        bgra,
    })
}
fn store(f: Frame, dir: &Path) -> R<Value> {
    let tmp = new_stage(dir, ".png")?.into_temp_path();
    unsafe {
        let factory = wic()?;
        let st = factory.CreateStream()?;
        st.InitializeFromFilename(PCWSTR(wide(&tmp).as_ptr()), GENERIC_WRITE.0)?;
        let enc = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&st, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut props = None;
        enc.CreateNewFrame(&mut frame, &mut props)?;
        let frame = frame.ok_or("Cannot create PNG frame")?;
        frame.Initialize(props.as_ref())?;
        frame.SetSize(f.w, f.h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        if fmt != GUID_WICPixelFormat32bppBGRA {
            return Err("Cannot preserve RGBA in PNG".into());
        }
        frame.WritePixels(f.h, f.w * 4, &f.bgra)?;
        frame.Commit()?;
        enc.Commit()?;
    }
    let path = tmp.keep()?;
    Ok(json!({"picks":[{"path":path,"name":"Clipboard.png","kind":"pixels"}],"failed":[]}))
}
pub(super) fn paste(o: &IDataObject, dir: &Path) -> R<Value> {
    for id in [CF_DIBV5.0, CF_DIB.0] {
        if offers(o, id) {
            let m = get(o, id, -1, TYMED_HGLOBAL.0 as u32)?;
            return store(with_bytes(&m, MAX_PIXELS + 4096, from_dib)?, dir);
        }
    }
    if let Ok(m) = get(o, CF_BITMAP.0, -1, TYMED_GDI.0 as u32)
        && m.0.tymed == TYMED_GDI.0 as u32
    {
        let f = unsafe {
            let src = wic()?.CreateBitmapFromHBITMAP(
                m.0.u.hBitmap,
                HPALETTE::default(),
                WICBitmapIgnoreAlpha,
            )?;
            read_source(&src.cast()?)?
        };
        return store(f, dir);
    }
    Err("Clipboard contains no supported original files or static bitmap".into())
}

#[cfg(test)]
pub(super) fn station_roundtrip(root: &Path, stage: &Path) -> R<()> {
    unsafe { OleInitialize(None)? };
    let frame = Frame {
        w: 2,
        h: 1,
        bgra: vec![0, 20, 255, 255, 144, 42, 12, 64],
    };
    let png = store(
        Frame {
            w: 2,
            h: 1,
            bgra: frame.bgra.clone(),
        },
        root,
    )?;
    let source = &png["picks"][0]["path"];
    assert_eq!(run("copy-pixels", &json!({"path":source}))?["copied"], 1);
    let imported = run("paste", &json!({"directory":stage}))?;
    assert_eq!(imported["picks"][0]["kind"], "pixels");
    let file = imported["picks"][0]["path"]
        .as_str()
        .ok_or("missing staged PNG")?;
    let object: IDataObject = unsafe { SHCreateDataObject(None, None, None)? };
    copy(&object, Path::new(file))?;
    let result = get(&object, CF_DIBV5.0, -1, TYMED_HGLOBAL.0 as u32)?;
    assert_eq!(with_bytes(&result, MAX_PIXELS, from_dib)?.bgra, frame.bgra);
    drop(result);
    drop(object);
    unsafe { OleUninitialize() };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v5_and_png_roundtrip_straight_alpha() -> R<()> {
        unsafe { OleInitialize(None)? };
        let root = tempfile::tempdir()?;
        let src = Frame {
            w: 2,
            h: 1,
            bgra: vec![0, 20, 255, 255, 144, 42, 12, 64],
        };
        let data = dib_v5(&src);
        assert_eq!(from_dib(&data)?.bgra, src.bgra);
        assert!(from_dib(&data[..124]).is_err());
        let out = store(from_dib(&data)?, root.path())?;
        let o: IDataObject = unsafe { SHCreateDataObject(None, None, None)? };
        copy(
            &o,
            Path::new(out["picks"][0]["path"].as_str().ok_or("missing PNG")?),
        )?;
        let check = get(&o, CF_DIBV5.0, -1, TYMED_HGLOBAL.0 as u32)?;
        assert_eq!(with_bytes(&check, MAX_PIXELS, from_dib)?.bgra, src.bgra);
        drop(check);
        drop(o);
        unsafe { OleUninitialize() };
        Ok(())
    }
}
