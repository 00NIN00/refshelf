use crate::{ProbeResult, wide};
use serde_json::{Value, json};
use std::{
    ffi::{CStr, CString, c_char, c_void},
    path::Path,
    ptr,
};
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::*,
    },
    core::{PCSTR, PCWSTR},
};

#[repr(C)]
struct HeifError {
    code: i32,
    subcode: i32,
    message: *const c_char,
}

fn check(error: HeifError) -> ProbeResult<()> {
    if error.code == 0 {
        return Ok(());
    }
    let message = if error.message.is_null() {
        "No decoder message".into()
    } else {
        unsafe { CStr::from_ptr(error.message).to_string_lossy().into_owned() }
    };
    Err(format!("libheif {}/{}: {message}", error.code, error.subcode).into())
}

struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

pub fn decode(path: &Path, dll: &Path) -> ProbeResult<Value> {
    let dll = dll.canonicalize()?;
    let filename = CString::new(crate::shell_parsing_name(&path.canonicalize()?)?)?;
    unsafe {
        let module = Module(LoadLibraryExW(
            PCWSTR(wide(&dll).as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )?);
        macro_rules! symbol {
            ($name:literal, $ty:ty) => {{
                let address = GetProcAddress(module.0, PCSTR(concat!($name, "\0").as_ptr()))
                    .ok_or(concat!("Missing libheif symbol: ", $name))?;
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(address)
            }};
        }
        let alloc = symbol!("heif_context_alloc", unsafe extern "C" fn() -> *mut c_void);
        let free = symbol!("heif_context_free", unsafe extern "C" fn(*mut c_void));
        let read = symbol!(
            "heif_context_read_from_file",
            unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void) -> HeifError
        );
        let primary = symbol!(
            "heif_context_get_primary_image_handle",
            unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> HeifError
        );
        let width = symbol!(
            "heif_image_handle_get_width",
            unsafe extern "C" fn(*const c_void) -> i32
        );
        let height = symbol!(
            "heif_image_handle_get_height",
            unsafe extern "C" fn(*const c_void) -> i32
        );
        let decode = symbol!(
            "heif_decode_image",
            unsafe extern "C" fn(
                *const c_void,
                *mut *mut c_void,
                i32,
                i32,
                *const c_void,
            ) -> HeifError
        );
        let plane = symbol!(
            "heif_image_get_plane_readonly",
            unsafe extern "C" fn(*const c_void, i32, *mut i32) -> *const u8
        );
        let release_image = symbol!("heif_image_release", unsafe extern "C" fn(*const c_void));
        let release_handle = symbol!(
            "heif_image_handle_release",
            unsafe extern "C" fn(*const c_void)
        );
        let version = symbol!("heif_get_version", unsafe extern "C" fn() -> *const c_char);
        let have_decoder = symbol!(
            "heif_have_decoder_for_format",
            unsafe extern "C" fn(i32) -> i32
        );
        let context = alloc();
        if context.is_null() {
            return Err("heif_context_alloc failed".into());
        }
        let (mut handle, mut image) = (ptr::null_mut(), ptr::null_mut());
        let outcome = (|| -> ProbeResult<Value> {
            if have_decoder(1) == 0 {
                return Err("HEVC decoder missing from native bundle".into());
            }
            check(read(context, filename.as_ptr(), ptr::null()))?;
            check(primary(context, &mut handle))?;
            let (w, h) = (width(handle), height(handle));
            if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) * 4 > 64 * 1024 * 1024 {
                return Err("Invalid or oversized HEIC frame".into());
            }
            check(decode(handle, &mut image, 1, 10, ptr::null()))?;
            let mut stride = 0;
            let data = plane(image, 10, &mut stride);
            if data.is_null() || stride < w * 3 {
                return Err("No interleaved RGB plane".into());
            }
            let length = usize::try_from(stride)?
                .checked_mul(usize::try_from(h)?)
                .filter(|n| *n <= 64 * 1024 * 1024)
                .ok_or("Oversized decoded HEIC plane")?;
            let pixels = std::slice::from_raw_parts(data, length);
            Ok(
                json!({"version":CStr::from_ptr(version()).to_string_lossy(),"width":w,"height":h,"rgb_bytes":pixels.len(),"nonzero_pixels":pixels.iter().any(|b| *b != 0),"system_wic_used":false}),
            )
        })();
        if !image.is_null() {
            release_image(image);
        }
        if !handle.is_null() {
            release_handle(handle);
        }
        free(context);
        outcome
    }
}
