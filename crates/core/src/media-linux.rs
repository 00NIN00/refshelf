use super::{Media, invalid, pixel_limit};
use crate::{Error, ImportRequest, identity};
use image::{AnimationDecoder, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::BufReader;
use std::path::Path;

pub(super) fn decode(
    path: &Path,
    kind: &'static str,
    request: &ImportRequest<'_>,
) -> Result<Media, Error> {
    let format = match kind {
        "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::WebP,
        _ => return Err(invalid("Unsupported Linux image format")),
    };
    let file = identity::open(path)?;
    let initial = identity::stamp(&file)?;
    let reader = BufReader::new(file.try_clone()?);
    let mut limits = Limits::default();
    limits.max_image_width = Some(128_000_000);
    limits.max_image_height = Some(128_000_000);
    limits.max_alloc = Some(512 * 1024 * 1024);
    let decoded = |error: image::ImageError| {
        invalid(format!("Linux image decoder rejected the file: {error}"))
    };
    let (width, height) = match format {
        ImageFormat::Gif => {
            let mut decoder = image::codecs::gif::GifDecoder::new(reader).map_err(decoded)?;
            let (w, h) = decoder.dimensions();
            pixel_limit(w, h)?;
            decoder.set_limits(limits).map_err(decoded)?;
            let mut frames = 0u32;
            for frame in decoder.into_frames() {
                request.check_cancel()?;
                frame.map_err(decoded)?;
                frames += 1;
            }
            if frames == 0 {
                return Err(invalid("Image has no frames"));
            }
            (w, h)
        }
        ImageFormat::WebP => {
            let mut decoder = image::codecs::webp::WebPDecoder::new(reader).map_err(decoded)?;
            let (w, h) = decoder.dimensions();
            pixel_limit(w, h)?;
            decoder.set_limits(limits).map_err(decoded)?;
            if decoder.has_animation() {
                let mut frames = 0u32;
                for frame in decoder.into_frames() {
                    request.check_cancel()?;
                    frame.map_err(decoded)?;
                    frames += 1;
                }
                if frames == 0 {
                    return Err(invalid("Image has no frames"));
                }
            } else {
                image::DynamicImage::from_decoder(decoder).map_err(decoded)?;
            }
            (w, h)
        }
        ImageFormat::Png => {
            let mut decoder = image::codecs::png::PngDecoder::new(reader).map_err(decoded)?;
            let (w, h) = decoder.dimensions();
            pixel_limit(w, h)?;
            decoder.set_limits(limits).map_err(decoded)?;
            if decoder.is_apng().map_err(decoded)? {
                let mut frames = 0u32;
                for frame in decoder.apng().map_err(decoded)?.into_frames() {
                    request.check_cancel()?;
                    frame.map_err(decoded)?;
                    frames += 1;
                }
                if frames == 0 {
                    return Err(invalid("Image has no frames"));
                }
            } else {
                image::DynamicImage::from_decoder(decoder).map_err(decoded)?;
            }
            (w, h)
        }
        _ => {
            let mut reader = ImageReader::with_format(reader, format);
            reader.limits(limits);
            let decoder = reader.into_decoder().map_err(decoded)?;
            let (w, h) = decoder.dimensions();
            pixel_limit(w, h)?;
            request.check_cancel()?;
            image::DynamicImage::from_decoder(decoder).map_err(decoded)?;
            (w, h)
        }
    };
    identity::unchanged(path, &file, &initial)?;
    Ok(Media {
        kind,
        width: Some(width),
        height: Some(height),
    })
}
