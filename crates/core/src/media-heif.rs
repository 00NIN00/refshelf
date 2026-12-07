use std::{
    ffi::{CStr, c_char, c_void},
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    sync::Mutex,
};

use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    },
};

use super::{Media, invalid, pixel_limit, unavailable};
use crate::{Error, ImportRequest, operations};

type Handle = *mut c_void;
type Release = unsafe extern "C" fn(Handle);

struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        // All decoder-owned objects are released before unloading the module.
        if !self.0.is_null() {
            unsafe { FreeLibrary(self.0) };
        }
    }
}

struct Resource(Handle, Release);
impl Drop for Resource {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // The matching libheif release function owns this resource's lifetime.
            unsafe { (self.1)(self.0) };
        }
    }
}

#[repr(C)]
struct HeifError {
    code: i32,
    subcode: i32,
    message: *const c_char,
}

fn check(error: HeifError) -> Result<(), Error> {
    if error.code == 0 {
        return Ok(());
    }
    let message = if error.message.is_null() {
        "No decoder message".into()
    } else {
        // libheif owns the NUL-terminated message for the duration of this call.
        unsafe { CStr::from_ptr(error.message) }.to_string_lossy()
    };
    let message = format!("libheif {}/{}: {message}", error.code, error.subcode);
    if error.subcode == 3000 {
        Err(unavailable(message))
    } else {
        Err(invalid(message))
    }
}

struct Input {
    reader: Mutex<BufReader<File>>,
    length: u64,
}

#[repr(C)]
struct Reader {
    version: i32,
    position: unsafe extern "C" fn(Handle) -> i64,
    read: unsafe extern "C" fn(Handle, usize, Handle) -> i32,
    seek: unsafe extern "C" fn(i64, Handle) -> i32,
    wait: unsafe extern "C" fn(i64, Handle) -> i32,
    version_two_unused: [Option<extern "C" fn()>; 4],
}

unsafe extern "C" fn position(data: Handle) -> i64 {
    // The HEIF context borrows this Input until it is freed.
    let input = unsafe { &*data.cast::<Input>() };
    input
        .reader
        .lock()
        .ok()
        .and_then(|mut file| file.stream_position().ok())
        .and_then(|offset| offset.try_into().ok())
        .unwrap_or(-1)
}

unsafe extern "C" fn seek(offset: i64, data: Handle) -> i32 {
    // The HEIF context borrows this Input until it is freed.
    let input = unsafe { &*data.cast::<Input>() };
    let valid = u64::try_from(offset).is_ok_and(|offset| {
        offset <= input.length
            && input
                .reader
                .lock()
                .is_ok_and(|mut file| file.seek(SeekFrom::Start(offset)).is_ok())
    });
    i32::from(!valid)
}

unsafe extern "C" fn wait(size: i64, data: Handle) -> i32 {
    // The HEIF context borrows this Input until it is freed.
    let input = unsafe { &*data.cast::<Input>() };
    if u64::try_from(size).is_ok_and(|size| size <= input.length) {
        0
    } else {
        2
    }
}

unsafe extern "C" fn read(output: Handle, size: usize, data: Handle) -> i32 {
    // libheif supplies writable storage of exactly size bytes. Input is valid for this call.
    let input = unsafe { &*data.cast::<Input>() };
    let Ok(mut file) = input.reader.lock() else {
        return 1;
    };
    let mut buffer = [0; 16 * 1024];
    let mut offset = 0;
    while offset < size {
        let bytes = (size - offset).min(buffer.len());
        if file.read_exact(&mut buffer[..bytes]).is_err() {
            return 1;
        }
        unsafe {
            ptr::copy_nonoverlapping(buffer.as_ptr(), output.cast::<u8>().add(offset), bytes)
        };
        offset += bytes;
    }
    0
}

#[repr(C)]
struct StrictOptionsPrefix {
    version: u8,
    ignore_transformations: u8,
    progress_callbacks: [Option<extern "C" fn()>; 3],
    progress_data: Handle,
    convert_hdr_to_8bit: u8,
    strict_decoding: u8,
}

pub(super) fn decode(path: &Path, request: &ImportRequest<'_>) -> Result<Media, Error> {
    let program = std::env::current_exe()?;
    let directory = request
        .heif_directory
        .as_deref()
        .unwrap_or_else(|| program.parent().unwrap());
    operations::require_windows_disk(directory)
        .map_err(|_| unavailable("HEIF requires an absolute local decoder directory"))?;
    let dll = directory.join("heif.dll");
    if !dll.is_file() || !directory.join("libde265.dll").is_file() {
        return Err(unavailable(
            "HEIC/HEIF requires trusted heif.dll and libde265.dll",
        ));
    }
    if std::env::var("LIBHEIF_SECURITY_LIMITS").is_ok_and(|value| value.eq_ignore_ascii_case("off"))
    {
        return Err(unavailable("HEIF decoder security limits must be enabled"));
    }
    let filename: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
    let file = File::open(path)?;
    let input = Input {
        length: file.metadata()?.len(),
        reader: Mutex::new(BufReader::new(file)),
    };
    let reader = Reader {
        version: 1,
        position,
        read,
        seek,
        wait,
        version_two_unused: [None; 4],
    };
    // These signatures and struct prefixes follow the libheif 1.23.7 public headers.
    unsafe {
        let module = Module(LoadLibraryExW(
            filename.as_ptr(),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        ));
        if module.0.is_null() {
            return Err(unavailable(format!(
                "Could not load the HEIF bundle: {}",
                std::io::Error::last_os_error()
            )));
        }
        macro_rules! function {
            ($name:literal, $signature:ty) => {{
                let address = GetProcAddress(module.0, concat!($name, "\0").as_ptr())
                    .ok_or_else(|| unavailable(concat!("Missing HEIF entry point: ", $name)))?;
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $signature>(address)
            }};
        }
        let version = function!("heif_get_version_number", unsafe extern "C" fn() -> u32);
        let available = function!(
            "heif_have_decoder_for_format",
            unsafe extern "C" fn(i32) -> i32
        );
        if version() < 0x0117_0700 || available(1) == 0 {
            return Err(unavailable(
                "HEIC requires libheif 1.23.7 or later with an HEVC decoder",
            ));
        }
        let alloc = function!("heif_context_alloc", unsafe extern "C" fn() -> Handle);
        let free = function!("heif_context_free", Release);
        let threads = function!(
            "heif_context_set_max_decoding_threads",
            unsafe extern "C" fn(Handle, i32)
        );
        let load = function!(
            "heif_context_read_from_reader",
            unsafe extern "C" fn(Handle, *const Reader, Handle, *const c_void) -> HeifError
        );
        let primary = function!(
            "heif_context_get_primary_image_ID",
            unsafe extern "C" fn(Handle, *mut u32) -> HeifError
        );
        let count = function!(
            "heif_context_get_number_of_top_level_images",
            unsafe extern "C" fn(Handle) -> i32
        );
        let ids = function!(
            "heif_context_get_list_of_top_level_image_IDs",
            unsafe extern "C" fn(Handle, *mut u32, i32) -> i32
        );
        let get_handle = function!(
            "heif_context_get_image_handle",
            unsafe extern "C" fn(Handle, u32, *mut Handle) -> HeifError
        );
        let free_handle = function!("heif_image_handle_release", Release);
        let get_width = function!(
            "heif_image_handle_get_width",
            unsafe extern "C" fn(Handle) -> i32
        );
        let get_height = function!(
            "heif_image_handle_get_height",
            unsafe extern "C" fn(Handle) -> i32
        );
        let options_alloc = function!(
            "heif_decoding_options_alloc",
            unsafe extern "C" fn() -> Handle
        );
        let options_free = function!("heif_decoding_options_free", Release);
        let decode = function!(
            "heif_decode_image",
            unsafe extern "C" fn(Handle, *mut Handle, i32, i32, Handle) -> HeifError
        );
        let free_image = function!("heif_image_release", Release);

        let context = Resource(alloc(), free);
        let options = Resource(options_alloc(), options_free);
        if context.0.is_null() || options.0.is_null() {
            return Err(unavailable("HEIF decoder allocation failed"));
        }
        let prefix = options.0.cast::<StrictOptionsPrefix>();
        if (*prefix).version < 3 {
            return Err(unavailable("HEIF decoder lacks strict decoding"));
        }
        (*prefix).strict_decoding = 1;
        threads(context.0, 0);
        check(load(
            context.0,
            &reader,
            (&raw const input).cast_mut().cast(),
            ptr::null(),
        ))?;
        let mut primary_id = 0;
        check(primary(context.0, &mut primary_id))?;
        let number = count(context.0);
        if !(1..=4096).contains(&number) {
            return Err(invalid("Invalid HEIF image count"));
        }
        let mut images = vec![0; number as usize];
        if ids(context.0, images.as_mut_ptr(), number) != number {
            return Err(invalid("Invalid HEIF image index"));
        }
        let mut dimensions = None;
        for id in images {
            request.check_cancel()?;
            let mut handle = Resource(ptr::null_mut(), free_handle);
            check(get_handle(context.0, id, &mut handle.0))?;
            if handle.0.is_null() {
                return Err(invalid("HEIF image handle is missing"));
            }
            let (w, h) = (get_width(handle.0) as u32, get_height(handle.0) as u32);
            pixel_limit(w, h)?;
            let mut image = Resource(ptr::null_mut(), free_image);
            // Native pixel layout avoids an extra full-frame RGB conversion.
            check(decode(handle.0, &mut image.0, 99, 99, options.0))?;
            if image.0.is_null() {
                return Err(invalid("HEIF decoder returned no image"));
            }
            if id == primary_id {
                dimensions = Some((w, h))
            }
        }
        let (width, height) = dimensions.ok_or_else(|| invalid("HEIF primary image is missing"))?;
        Ok(Media {
            kind: "heif",
            width: Some(width),
            height: Some(height),
        })
    }
}
