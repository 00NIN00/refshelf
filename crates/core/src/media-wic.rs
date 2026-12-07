use std::{os::windows::ffi::OsStrExt, path::Path};

use windows::{
    Win32::{
        Foundation::{GENERIC_READ, RPC_E_CHANGED_MODE, WINCODEC_ERR_COMPONENTNOTFOUND},
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatGif, GUID_ContainerFormatJpeg,
            GUID_ContainerFormatPng, GUID_ContainerFormatWebp, GUID_WICPixelFormat32bppRGBA,
            IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
            WICDecodeMetadataCacheOnLoad, WICRect,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
    },
    core::PCWSTR,
};

use super::{Media, invalid, pixel_limit, unavailable};
use crate::{Error, ImportRequest};

struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // COM requires one matching call for each successful initialization on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn decode_error(error: windows::core::Error) -> Error {
    if error.code() == WINCODEC_ERR_COMPONENTNOTFOUND {
        unavailable(format!(
            "Windows has no WIC decoder for this image: {error}"
        ))
    } else {
        invalid(format!("WIC rejected the image: {error}"))
    }
}

pub(super) fn decode(
    path: &Path,
    kind: &'static str,
    request: &ImportRequest<'_>,
) -> Result<Media, Error> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let expected = match kind {
        "jpeg" => GUID_ContainerFormatJpeg,
        "png" => GUID_ContainerFormatPng,
        "gif" => GUID_ContainerFormatGif,
        "webp" => GUID_ContainerFormatWebp,
        _ => return Err(invalid("Unexpected WIC image format")),
    };
    // All WIC interfaces and the NUL-terminated path stay on the initialized calling thread.
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        if init.is_err() && init != RPC_E_CHANGED_MODE {
            return Err(unavailable(format!(
                "Could not initialize WIC COM: {init:?}"
            )));
        }
        let _apartment = Apartment(init.is_ok());
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|error| unavailable(format!("Could not start WIC: {error}")))?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(path.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .map_err(decode_error)?;
        if decoder.GetContainerFormat().map_err(decode_error)? != expected {
            return Err(invalid("WIC identified a different image container"));
        }
        let count = decoder.GetFrameCount().map_err(decode_error)?;
        if count == 0 {
            return Err(invalid("Image has no frames"));
        }
        let (mut width, mut height) = (None, None);
        for index in 0..count {
            request.check_cancel()?;
            let frame = decoder.GetFrame(index).map_err(decode_error)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).map_err(decode_error)?;
            pixel_limit(w, h)?;
            if index == 0 {
                width = Some(w);
                height = Some(h);
            }
            let converter = factory.CreateFormatConverter().map_err(decode_error)?;
            converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .map_err(decode_error)?;
            let stride = w * 4;
            let rows = ((1024 * 1024 / stride).max(1)).min(h);
            let mut pixels = vec![0; (rows * stride) as usize];
            for y in (0..h).step_by(rows as usize) {
                request.check_cancel()?;
                let rows = rows.min(h - y);
                let region = WICRect {
                    X: 0,
                    Y: y as i32,
                    Width: w as i32,
                    Height: rows as i32,
                };
                converter
                    .CopyPixels(&region, stride, &mut pixels[..(rows * stride) as usize])
                    .map_err(decode_error)?;
            }
        }
        Ok(Media {
            kind,
            width,
            height,
        })
    }
}
