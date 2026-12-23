# RefShelf 0.1.0-alpha.2: Windows x64

[English getting started](en/getting-started.md) · [Русский быстрый старт](ru/getting-started.md)

1. Download the ZIP and its matching `.sha256` from the [official release](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2).
2. In PowerShell, run `Get-FileHash -Algorithm SHA256 .\RefShelf-0.1.0-alpha.2-windows-x64.zip` and compare the entire hex digest with the downloaded checksum. Do not open an unexpected or mismatching archive.
3. Extract the whole ZIP to a writable folder and open `RefShelf.exe`. Do not launch it from inside the ZIP or move the EXE apart from its supporting files.
4. Start with a new test library. Keep original media and a separate backup; the app’s catalog snapshot is not a backup of all media.

This alpha is unsigned. Windows may show an unrecognized-publisher prompt or prevent launch. If Windows or organizational policy blocks it, stop; do not disable protections. A checksum checks the bytes, not the publisher’s identity. See [Microsoft’s SmartScreen overview for Windows developers](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation).

This is a portable application, not an installer. It ships its Electron runtime; Node and Cargo are build tools, not app prerequisites. It does not ship a standalone FFmpeg or HEIF codec bundle. Quick MP4/WebM import checks the container signature; full stream validation needs a separately approved FFmpeg. Video thumbnails and playback depend on actual stream/decoder support. HEIC/HEIF import needs separately trusted decoder DLLs and their dependencies; HEIC/HEIF desktop preview is not supported in this alpha. Do not place unknown executables or DLLs beside RefShelf.

`BUILD-INFO.json` identifies the source commit and build inputs. `SHA256SUMS` covers the shipped payload. License inventory and texts: `RUNTIME-NOTICES.json`, `licenses/`, `REFSHELF-LICENSE.txt`, Electron’s `LICENSE` and `LICENSES.chromium.html`.
