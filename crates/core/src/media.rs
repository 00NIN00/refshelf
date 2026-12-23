use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::{Error, ErrorCode, ImportRequest, VideoValidation, operations};

#[cfg(windows)]
#[path = "media-heif.rs"]
mod heif;
#[cfg(target_os = "linux")]
mod heif {
    use super::*;
    pub(super) fn decode(_: &Path, _: &ImportRequest<'_>) -> Result<Media, Error> {
        Err(unavailable(
            "HEIC/HEIF decoder is not available in the Linux preview",
        ))
    }
}
#[cfg(windows)]
#[path = "media-wic.rs"]
mod wic;
#[cfg(target_os = "linux")]
#[path = "media-linux.rs"]
mod wic;

pub(crate) struct Media {
    pub kind: &'static str,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidMedia, message)
}

fn unavailable(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::DecoderUnavailable, message)
}

fn suffix(file: &mut File, expected: &[u8]) -> Result<(), Error> {
    let mut bytes = vec![0; expected.len()];
    let matches = file.seek(SeekFrom::End(-(expected.len() as i64))).is_ok()
        && file.read_exact(&mut bytes).is_ok()
        && bytes == expected;
    if matches {
        Ok(())
    } else {
        Err(invalid("The image footer is truncated or invalid"))
    }
}

// Read markers through a fixed buffer. A segment payload can contain marker
// bytes (for example Exif thumbnails), and entropy data can contain stuffed
// FF 00 or restart markers. None of those end the primary JPEG image.
fn jpeg_marker(reader: &mut impl BufRead, request: &ImportRequest<'_>) -> Result<u8, Error> {
    loop {
        request.check_cancel()?;
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Err(invalid("The JPEG is missing its end-of-image marker"));
        }
        let marker = bytes.iter().position(|byte| *byte == 0xff);
        let consumed = marker.map_or(bytes.len(), |index| index + 1);
        reader.consume(consumed);
        if marker.is_some() {
            break;
        }
    }
    loop {
        request.check_cancel()?;
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return Err(invalid("The JPEG is missing its end-of-image marker"));
        }
        if let Some(index) = bytes.iter().position(|byte| *byte != 0xff) {
            let code = bytes[index];
            reader.consume(index + 1);
            return Ok(code);
        }
        let consumed = bytes.len();
        reader.consume(consumed);
    }
}

fn jpeg_end(file: &mut File, request: &ImportRequest<'_>) -> Result<(), Error> {
    file.seek(SeekFrom::Start(2))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut saw_frame = false;
    let mut saw_scan = false;
    let mut in_scan = false;
    loop {
        let marker = jpeg_marker(&mut reader, request)?;
        match marker {
            0 | 0xd0..=0xd7 if in_scan => continue,
            1 => continue, // TEM has no segment length.
            0xd9 if saw_scan => return Ok(()),
            0xd8 | 0xd9 => return Err(invalid("Invalid JPEG image marker order")),
            0xc0..=0xfe if !(0xd0..=0xd7).contains(&marker) => (),
            _ => return Err(invalid("Invalid JPEG marker")),
        }

        let mut length = [0; 2];
        reader.read_exact(&mut length).map_err(|error| {
            if error.kind() == std::io::ErrorKind::UnexpectedEof {
                invalid("Truncated JPEG segment length")
            } else {
                error.into()
            }
        })?;
        let length = usize::from(u16::from_be_bytes(length));
        if length < 2 {
            return Err(invalid("Invalid JPEG segment length"));
        }
        // SOF markers describe the frame; C4, C8 and CC are not SOF.
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            if length < 8 {
                return Err(invalid("Invalid JPEG frame header"));
            }
            saw_frame = true;
        }
        if marker == 0xda {
            if !saw_frame || length < 8 {
                return Err(invalid("Invalid JPEG scan header"));
            }
            saw_scan = true;
        }
        let mut remaining = length - 2;
        while remaining != 0 {
            request.check_cancel()?;
            let available = reader.fill_buf()?.len();
            if available == 0 {
                return Err(invalid("Truncated JPEG segment payload"));
            }
            let consumed = remaining.min(available);
            reader.consume(consumed);
            remaining -= consumed;
        }
        // A DNL (define number of lines) segment may appear within a scan.
        in_scan = marker == 0xda || (in_scan && marker == 0xdc);
    }
}
fn variable_int(data: &[u8]) -> Option<(usize, usize)> {
    let width = data.first()?.leading_zeros() as usize + 1;
    let bytes = data.get(..width)?;
    if width > 4 {
        return None;
    }
    let value = bytes[1..]
        .iter()
        .fold(usize::from(bytes[0] & (0xff >> width)), |value, byte| {
            (value << 8) | usize::from(*byte)
        });
    Some((value, width))
}

fn is_webm(header: &[u8]) -> Option<(bool, usize)> {
    let (size, width) = variable_int(header.get(4..)?)?;
    let mut elements = header.get(4 + width..4 + width + size)?;
    let mut webm = None;
    while !elements.is_empty() {
        let (_, id_width) = variable_int(elements)?;
        let (size, width) = variable_int(elements.get(id_width..)?)?;
        let data = elements.get(id_width + width..id_width + width + size)?;
        if elements.get(..id_width)? == [0x42, 0x82] {
            if webm.is_some() {
                return None;
            }
            webm = Some(data == b"webm");
        }
        elements = elements.get(id_width + width + size..)?;
    }
    webm.map(|recognized| (recognized, 4 + width + size))
}

const QUICKTIME_UNSUPPORTED: &str = "QuickTime (MOV) is not supported. Export the video as MP4; changing the file extension is not enough.";

// Reject only an unambiguous qt-only ftyp. Mixed, incomplete, oversized, or
// unfamiliar signatures take the original staged-validation path. The source
// handle is pinned by import_one; its subsequent fingerprint pass rewinds it.
pub(crate) fn reject_obvious_quicktime(file: &mut File, length: u64) -> Result<(), Error> {
    if length < 16 {
        return Ok(());
    }
    let mut prefix = [0; 16];
    file.read_exact(&mut prefix)?;
    if &prefix[4..12] != b"ftypqt  " {
        return Ok(());
    }
    let size = u32::from_be_bytes(prefix[..4].try_into().unwrap()) as usize;
    if !(16..=8192).contains(&size) || !size.is_multiple_of(4) || size as u64 > length {
        return Ok(());
    }
    let mut compatible = vec![0; size - 16];
    file.read_exact(&mut compatible)?;
    if compatible
        .as_chunks::<4>()
        .0
        .iter()
        .all(|brand| brand == b"qt  ")
    {
        return Err(Error::new(
            ErrorCode::UnsupportedMedia,
            QUICKTIME_UNSUPPORTED,
        ));
    }
    Ok(())
}

pub(crate) fn validate(path: &Path, request: &ImportRequest<'_>) -> Result<Media, Error> {
    validate_with_mode(path, request, VideoValidation::Full)
}

pub(crate) fn validate_with_mode(
    path: &Path,
    request: &ImportRequest<'_>,
    mode: VideoValidation,
) -> Result<Media, Error> {
    validate_file(path, None, request, mode)
}

// The source scanner already holds a normal file open without write or delete share.
// Read its signature and structure through that same handle. The image/video
// decoder still opens its own input by pathname when the selected mode needs it.
pub(crate) fn validate_with_open_file(
    path: &Path,
    file: &mut File,
    request: &ImportRequest<'_>,
    mode: VideoValidation,
) -> Result<Media, Error> {
    validate_file(path, Some(file), request, mode)
}

fn validate_file(
    path: &Path,
    existing: Option<&mut File>,
    request: &ImportRequest<'_>,
    mode: VideoValidation,
) -> Result<Media, Error> {
    request.check_cancel()?;
    let mut opened = None;
    let file = match existing {
        Some(file) => {
            file.rewind()?;
            file
        }
        None => opened.insert(File::open(path)?),
    };
    let length = file.metadata()?.len();
    let mut header = Vec::new();
    (&mut *file).take(8192).read_to_end(&mut header)?;
    let kind = if header.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg_end(file, request)?;
        "jpeg"
    } else if header.starts_with(b"\x89PNG\r\n\x1a\n") {
        suffix(file, b"\0\0\0\0IEND\xaeB\x60\x82")?;
        "png"
    } else if header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a") {
        suffix(file, &[0x3b])?;
        "gif"
    } else if header.starts_with(b"RIFF") && header.get(8..12) == Some(b"WEBP") {
        let declared = u32::from_le_bytes(header[4..8].try_into().unwrap());
        if u64::from(declared) + 8 != length {
            return Err(invalid("The WebP RIFF length does not match the file"));
        }
        "webp"
    } else if header.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return match is_webm(&header) {
            Some((true, end)) if mode == VideoValidation::Quick && length < end as u64 + 5 => {
                Err(invalid("WebM has no complete following element header"))
            }
            Some((true, _)) => video(path, "webm", request, mode),
            Some((false, _)) => Err(Error::new(
                ErrorCode::UnsupportedMedia,
                "Matroska container is not WebM",
            )),
            None => Err(invalid("Invalid or truncated WebM header")),
        };
    } else if header.get(4..8) == Some(b"ftyp") {
        let size = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let types = header
            .get(8..size)
            .filter(|types| types.len() >= 8 && types.len() % 4 == 0)
            .ok_or_else(|| invalid("Invalid or truncated media file type box"))?;
        let brands = || {
            types
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != 1)
                .map(|(_, brand)| brand)
        };
        if brands().any(|brand| matches!(brand, b"avif" | b"avis")) {
            return Err(Error::new(
                ErrorCode::UnsupportedMedia,
                "AVIF is outside the supported formats",
            ));
        }
        if brands().any(|brand| {
            matches!(
                brand,
                b"heic"
                    | b"heix"
                    | b"hevc"
                    | b"hevx"
                    | b"heim"
                    | b"heis"
                    | b"hevm"
                    | b"hevs"
                    | b"mif1"
                    | b"msf1"
            )
        }) {
            drop(opened);
            return heif::decode(path, request);
        }
        if brands().any(|brand| {
            matches!(
                brand,
                b"isom"
                    | b"iso2"
                    | b"iso3"
                    | b"iso4"
                    | b"iso5"
                    | b"iso6"
                    | b"iso7"
                    | b"iso8"
                    | b"mp41"
                    | b"mp42"
                    | b"avc1"
                    | b"av01"
                    | b"dash"
                    | b"M4V "
            )
        }) {
            if mode == VideoValidation::Quick && length < size as u64 + 8 {
                return Err(invalid("MP4 has no complete following box header"));
            }
            return video(path, "mp4", request, mode);
        }
        if brands().any(|brand| brand == b"qt  ") {
            return Err(Error::new(
                ErrorCode::UnsupportedMedia,
                QUICKTIME_UNSUPPORTED,
            ));
        }
        return Err(Error::new(
            ErrorCode::UnsupportedMedia,
            "Unsupported media file type brand",
        ));
    } else {
        return Err(Error::new(
            ErrorCode::UnsupportedMedia,
            "Expected JPEG, PNG, GIF, WebP, HEIC/HEIF, MP4, or WebM content",
        ));
    };
    drop(opened);
    wic::decode(path, kind, request)
}

fn video(
    path: &Path,
    kind: &'static str,
    request: &ImportRequest<'_>,
    mode: VideoValidation,
) -> Result<Media, Error> {
    let media = Media {
        kind,
        width: None,
        height: None,
    };
    if mode == VideoValidation::Quick {
        return Ok(media);
    }
    #[cfg(windows)]
    let default = std::env::current_exe()?.with_file_name("ffmpeg.exe");
    #[cfg(target_os = "linux")]
    let default = Path::new("/usr/bin/ffmpeg").to_path_buf();
    let exe = request.ffmpeg.as_deref().unwrap_or(&default);
    operations::require_windows_disk(exe)
        .map_err(|_| unavailable("FFmpeg must be configured by absolute local executable path"))?;
    operations::require_windows_disk(path)?;
    #[cfg(windows)]
    let bad_name = exe
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("exe"));
    #[cfg(target_os = "linux")]
    let bad_name = false;
    if bad_name || !exe.is_file() {
        return Err(unavailable(
            "FFmpeg executable is required for full MP4 and WebM validation",
        ));
    }
    let mut command = Command::new(exe);
    command
        .current_dir(exe.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-xerror",
            "-abort_on",
            "empty_output_stream",
            "-max_alloc",
            "268435456",
            "-protocol_whitelist",
            "file",
            "-err_detect",
            "explode",
            "-threads",
            "2",
        ]);
    if kind == "mp4" {
        command.args(["-f", "mov", "-enable_drefs", "0"]);
    } else {
        command.args(["-f", "matroska"]);
    }
    let mut child = command
        .arg("-i")
        .arg(path)
        .args(["-map", "0:V", "-map", "0:a?", "-f", "null", "-"])
        .spawn()
        .map_err(|error| unavailable(format!("Could not start FFmpeg: {error}")))?;
    let started = Instant::now();
    loop {
        let checked = request.check_cancel().and_then(|()| {
            if started.elapsed() < Duration::from_secs(30 * 60) {
                Ok(())
            } else {
                Err(invalid("FFmpeg validation exceeded 30 minutes"))
            }
        });
        let result = checked.and_then(|()| child.try_wait().map_err(Into::into));
        match result {
            Ok(Some(exit)) if exit.success() => return Ok(media),
            Ok(Some(exit)) => {
                return Err(invalid(format!(
                    "FFmpeg could not decode all video/audio streams ({exit})"
                )));
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    }
}

fn pixel_limit(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 128_000_000 {
        Err(invalid("Media frame is empty or exceeds 128 megapixels"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod signature_video_tests {
    use super::*;
    #[test]
    fn usb_scan_signature_uses_existing_handle_after_hashing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.mp4");
        let bytes = b"\0\0\0\x14ftypisom\0\0\0\0mp42\0\0\0\x09mdat\0";
        std::fs::write(&path, bytes).unwrap();
        let mut file = crate::identity::open(&path).unwrap();
        crate::identity::stream(&mut file, std::io::sink(), || Ok(())).unwrap();
        let never_open = dir.path().join("absent.mp4");
        let validated = validate_with_open_file(
            &never_open,
            &mut file,
            &ImportRequest::default(),
            VideoValidation::Quick,
        )
        .unwrap();
        assert_eq!(validated.kind, "mp4");
    }

    #[test]
    fn quick_accepts_video_signatures_without_decoder_and_full_requires_it() {
        let dir = tempfile::tempdir().unwrap();
        let request = ImportRequest {
            ffmpeg: Some(dir.path().join("missing.exe")),
            ..Default::default()
        };
        for (kind, bytes) in [
            (
                "mp4",
                &b"\x00\x00\x00\x14ftypisom\x00\x00\x00\x00mp42\x00\x00\x00\x09mdat\x00"[..],
            ),
            (
                "webm",
                &b"\x1a\x45\xdf\xa3\x87\x42\x82\x84webm\x18\x53\x80\x67\xff\x00"[..],
            ),
        ] {
            let path = dir.path().join("staged.tmp");
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(
                validate_with_mode(&path, &request, VideoValidation::Quick)
                    .map(|m| m.kind)
                    .unwrap(),
                kind
            );
            assert!(
                matches!(validate(&path,&request), Err(e) if e.code() == ErrorCode::DecoderUnavailable)
            );
        }
    }

    #[test]
    fn distinguishes_quicktime_only_from_compatible_mp4_and_image_brands() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("named.mp4");
        let request = ImportRequest {
            ffmpeg: Some(dir.path().join("missing.exe")),
            heif_directory: Some(dir.path().to_path_buf()),
            ..Default::default()
        };
        std::fs::write(
            &path,
            b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  \x00\x00\x00\x09mdat\x00",
        )
        .unwrap();
        for mode in [VideoValidation::Quick, VideoValidation::Full] {
            let error = validate_with_mode(&path, &request, mode).err().unwrap();
            assert_eq!(error.code(), ErrorCode::UnsupportedMedia);
            assert_eq!(error.to_string(), QUICKTIME_UNSUPPORTED);
        }

        // Compatibility with a supported MP4 brand is enough, even when
        // the major brand names a different profile.
        for bytes in [
            &b"\x00\x00\x00\x14ftypzzzz\x00\x00\x00\x00mp42\x00\x00\x00\x09mdat\x00"[..],
            &b"\x00\x00\x00\x18ftypqt  \x00\x00\x00\x00qt  mp42\x00\x00\x00\x09mdat\x00"[..],
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(
                validate_with_mode(&path, &request, VideoValidation::Quick)
                    .map(|media| media.kind)
                    .unwrap(),
                "mp4"
            );
            assert!(
                matches!(validate(&path, &request), Err(e) if e.code() == ErrorCode::DecoderUnavailable)
            );
        }

        // An MP4-compatible code cannot override a still-image brand, and
        // brand-like bytes in the minor-version slot aren't a brand.
        for (bytes, code) in [
            (
                &b"\x00\x00\x00\x14ftypavif\x00\x00\x00\x00mp42\x00\x00\x00\x09mdat\x00"[..],
                ErrorCode::UnsupportedMedia,
            ),
            (
                &b"\x00\x00\x00\x14ftypheic\x00\x00\x00\x00mp42\x00\x00\x00\x09mdat\x00"[..],
                ErrorCode::DecoderUnavailable,
            ),
            (
                &b"\x00\x00\x00\x14ftypzzzzmp42xxxx\x00\x00\x00\x09mdat\x00"[..],
                ErrorCode::UnsupportedMedia,
            ),
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(
                matches!(validate_with_mode(&path, &request, VideoValidation::Quick), Err(e) if e.code() == code),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn quick_rejects_unrecognized_or_truncated_video_headers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not-video.mp4");
        for bytes in [
            &b"unrelated file bytes"[..],
            &b"\x00\x00\x00\x20ftypisom"[..],
            &b"\x00\x00\x00\x10ftypisom\x00\x00\x00\x00"[..],
            &b"\x1a\x45\xdf\xa3\x87\x42\x82\x84web"[..],
            &b"\x1a\x45\xdf\xa3\x87\x42\x82\x84webm"[..],
            &b"\x1a\x45\xdf\xa3\x8b\x42\x82\x88matroska"[..],
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(
                matches!(validate_with_mode(&path,&ImportRequest::default(),VideoValidation::Quick), Err(e) if matches!(e.code(), ErrorCode::InvalidMedia | ErrorCode::UnsupportedMedia))
            );
        }
    }
}
