# RefShelf 0.1.0-alpha.2 — Windows release notes

**English** · [Русский](../ru/windows-alpha2.md) · [Documentation](index.md)

Published on 2026-12-23: [Windows x64 portable alpha](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2), not an installer. The archive is unsigned. The previous [alpha.1](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1) remains unchanged as a historical release.

## What's new since alpha.1

- **Connected folders:** manage connected directories directly in the desktop app. Index files in place without copying; rescan one or all folders, review warnings, disconnect without deleting originals. Availability reflects the last scan rather than live monitoring.
- **Gallery responsiveness:** prioritize visible thumbnails while limiting concurrent work and keeping a bounded cache; source images remain untouched. Fix preview for supported JPEG/PNG/GIF/WebP signatures with another supported image extension.
- **Smart collections:** create a blank rule or start from the current search, edit saved rules using the same include/exclude tag controls, and preview the result count. Only saving applies changes; older rules retain their original semantics.
- **Imports and source scans:** reduce repeat reads for small files, use a quick signature/footer check for scan candidates, and request import-review thumbnails only for the visible region. Progress shows an estimated remaining duration when enough work has been measured, not a promise or an estimated overall percentage for multiple folders.
- **Notifications:** mark displayed unread notifications as read with one action without deleting their history.
- Updated English/Russian guides and regression tests.

Changes: [#37](https://github.com/00NIN00/refshelf/pull/37), [#38](https://github.com/00NIN00/refshelf/pull/38). Library/catalog formats and CLI API version are unchanged.

## Before first use

Extract the entire verified archive into a writable folder and run RefShelf.exe. Keep supporting files together; no Node or Rust installation is needed for use. Start with a new disposable library, and keep an independent backup of media. A catalog snapshot is not a media backup. Do not bypass Windows protections.

Full video validation requires separately trusted FFmpeg; the archive includes neither standalone FFmpeg nor a HEIF decoder bundle. HEIC/HEIF full desktop preview is not supported. A successful import does not guarantee playback or compatibility with every app. Clean consumer Windows and broad third-party compatibility remain unverified. There is no Linux build in this release; Linux is a separate subsequent candidate.

See [Formats](formats.md), [Quick start](getting-started.md) and [release policy](../RELEASES.md). Verify the detached SHA-256 supplied with the exact archive. BUILD-INFO.json records its source commit and SHA256SUMS covers the extracted payload.

## Exact release archive

- [Download Windows x64](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.2/RefShelf-0.1.0-alpha.2-windows-x64.zip) · [SHA-256 file](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.2/RefShelf-0.1.0-alpha.2-windows-x64.zip.sha256)
- Source commit: `9cd477550cfb8469160c4ad019c7f42cbb9fa981`
- ZIP SHA-256: `a85a57074c9ade39133f3705424e370256e6cb77e0682d5442f3da9275f0a6aa` (164,849,414 bytes)

The original candidate was extracted, checksum-verified and manually accepted at G6. After publication, the public ZIP was downloaded again; its SHA-256 and size match the approved archive, and the downloaded detached checksum matches. Local Windows developer-host tests: 124 Rust tests passed (8 explicitly ignored), 36 Node tests, typecheck, prototype verification, 15 renderer checks on extracted build, and the isolated real Electron/CLI smoke. All six PR checks passed. These checks do not certify a clean consumer Windows installation.
