# Linux x64 development preview

[Русский](../ru/linux-preview.md) | [Documentation](index.md)

Linux support is being developed under [P11](https://github.com/00NIN00/refshelf/issues/13). This is a development candidate, not an accepted Linux release or a replacement for the published Windows alpha.

On a supported Linux x64 desktop, extract the candidate archive to a new folder. Run `./RefShelf` from that folder; the CLI executable is `resources/refshelf`. Do not run RefShelf as root or turn off Chromium's sandbox. Your system needs normal Electron library dependencies and an enabled user namespace sandbox. Install distribution-provided FFmpeg (normally `/usr/bin/ffmpeg`) for full MP4/WebM validation; it is not included in the archive.

Create a new empty test library before using valuable files. The format and SHA-256 fingerprints remain the same as Windows. JPEG, PNG, GIF and WebP validation, import, read-only connected folder indexing, metadata, searches, collections and bounded image thumbnails are provided. Linux directory handles cannot prevent non-cooperating applications from renaming or changing files; the core checks identity and content and fails closed on detected changes, but simultaneous external modifications are not supported. Use portable names and keep the library on a local filesystem.

Clipboard transport uses the distribution-provided [wl-clipboard](https://github.com/bugaevc/wl-clipboard) on Wayland or [xclip](https://github.com/astrand/xclip) on X11 (normally under /usr/bin). It supports local file URI lists and PNG pixels; a cut clipboard is imported by copying, never by moving. The clipboard helpers are not bundled.

Copying static image pixels from a catalog card captures bounded bytes directly from its verified open file descriptor and checks the recorded SHA-256 before decoding. Copying file URIs, outward drag, and opening in another application instead hand over live paths, not immutable byte snapshots. Do not edit, rename, or replace files concurrently with these operations; the receiving application may open a pathname after RefShelf releases its descriptor.

Physical file rename and recycling are disabled for both owned and connected files in this development preview. Linux pathname moves cannot be made conditional on the verified source inode; the safe staged implementation and its recovery tests are still required. No file is moved or deleted by these commands. Metadata snapshots may be created and checked, but restoration is disabled on Linux until SQLite and all destination writes can be anchored safely. A failed import can leave its stage and pending journal for manual review instead of deleting a potentially substituted path. Keep valuable libraries backed up.

Still awaiting platform implementation/verification: safe physical file rename/recycle, including cross-device trash, snapshot restore and closed-library hot-journal recovery, HEIC/HEIF decoding, video thumbnails, and real Wayland/Niri clipboard/drag interoperability. A failed operation does not authorize permanent deletion. The separate Linux acceptance gate remains open; Windows, headless and X11 tests do not establish native Wayland/Niri compatibility.

Developers build the unsigned candidate with `tools/package-linux-preview.sh --install-dependencies` on Linux x64 from a clean commit using the pinned toolchains. Linux CI separately runs an X11 smoke on a disposable Xvfb display with the actual packaged app, not the user clipboard. The script creates a fresh ignored output folder, records runtime licenses, validates the extracted checksums and runs disposable CLI import/check. It never uploads or changes a release.
