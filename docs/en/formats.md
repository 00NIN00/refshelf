# Formats and compatibility

**English** · [Русский](../ru/formats.md) · [Documentation](index.md)

These limits apply to the [published Windows x64 alpha 0.1.0-alpha.1](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1), source `8ca52e8`. Earlier private candidates are not this download. A successful import does **not** guarantee a thumbnail, playback or transfer into every app.

| Media | What works and what to check |
| --- | --- |
| JPEG/JPG/JFIF, PNG, WebP, GIF | Windows handles these image families. A particular variant may lack a thumbnail. GIF animation plays in the full preview. |
| MP4, WebM | By default import checks the container signature, not audio or video playback. Full stream validation requires a separately trusted, compatible FFmpeg executable. Playback and thumbnails depend on the streams and Windows/Electron decoder support. A QuickTime-only MOV renamed to MP4 is still not MP4. |
| HEIC/HEIF | Import requires compatible, trusted `heif.dll`, `libde265.dll` and their dependencies. The desktop full preview does not support HEIC/HEIF; thumbnails and copying pixels depend on Windows codecs and are not guaranteed. |
| AVIF, SVG, BMP, TIFF | Outside this alpha's supported formats. |

In development builds with the image preview fix, a cataloged JPEG, PNG, GIF or WebP can preview correctly under another supported image extension: for example, a PNG named .jpg. RefShelf checks the actual file signature and does not rename, move or re-encode the original. Unsupported extensions and incorrect or unknown signatures are still rejected. This fix is not in the published ZIP.

The archive includes neither standalone FFmpeg nor a HEIF decoder bundle. Do not place unknown executables or DLLs beside RefShelf. Tests with sample files and fresh profiles do not establish compatibility on every clean Windows installation. For clipboard and drag-and-drop, both apps must support the transferred format; compatibility is not claimed for PureRef, Figma or Miro.

Inside the archive, `BUILD-INFO.json` identifies the source and build inputs, `SHA256SUMS` covers the payload, and `RUNTIME-NOTICES.json` and `licenses/` describe third-party components. For the archive checksum and first run, see [getting started](getting-started.md).
