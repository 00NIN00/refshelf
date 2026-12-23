//! Bounded Linux thumbnail decoding. Input is a trusted helper path, not renderer API.
use crate::identity;
use image::{ImageDecoder, ImageFormat, ImageReader, Limits};
use serde_json::Value;
use std::{
    io::{BufReader, Cursor},
    path::Path,
};

pub fn thumbnail_png(request: &Value) -> Result<Vec<u8>, String> {
    let path = Path::new(request["path"].as_str().ok_or("Missing path")?);
    if !path.is_absolute() {
        return Err("Expected absolute path".into());
    }
    let size = request["size"]
        .as_u64()
        .filter(|n| matches!(n, 128 | 256 | 512))
        .ok_or("Invalid thumbnail size")? as u32;
    let file = identity::open(path).map_err(|e| e.to_string())?;
    let initial = identity::stamp(&file).map_err(|e| e.to_string())?;
    let mut reader = ImageReader::new(BufReader::new(file.try_clone().map_err(|e| e.to_string())?))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP)
    ) {
        return Err("Unsupported thumbnail format".into());
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 128_000_000 {
        return Err("Unbounded source dimensions".into());
    }
    let image = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    // Always return a PNG no larger than the requested bounds, never original bytes.
    let thumb = image.thumbnail(size, size);
    let mut output = Cursor::new(Vec::new());
    thumb
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    identity::unchanged(path, &file, &initial).map_err(|e| e.to_string())?;
    Ok(output.into_inner())
}
