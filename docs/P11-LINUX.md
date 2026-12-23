# P11 implementation and acceptance boundary (2026-12-23)

The owner authorized P11 after accepting the smart-collection and import improvements. The Windows alpha remains a separate release. The Linux development candidate keeps the existing Rust/SQLite and Electron/React architecture and library format; there is no GUI rewrite.

## Evidence collected on Linux x86_64 (Debian 13, Rust 1.100.1, Node 24, Electron 45.8.2)

- Linux adapter tests verify SHA-256 interoperability, refusal of symbolic-link chains, and atomic no-replace publication.
- CLI import tests verify Unicode filenames, duplicate recognition, exact original and copied bytes, refusal of malformed files, case-sensitive source paths, and no copying or mutation of external originals. Linux import stage and publication writes use held directory descriptors, exclusive creation and no-replace semantics. Deterministic parent-swap regressions are provided; uncertain stages and journals are retained. Image decoding and bounded thumbnail framing work on Linux.
- Native clipboard MIME transport uses explicit local Wayland/X11 utilities. URI and access validation are covered by tests. Static catalog pixel copying captures bounded bytes from a verified descriptor and rechecks the digest; file URI, drag and external-open hand off live paths. A real external application's receipt is not established by those tests.
- Review found that a Linux pathname rename could move a replacement inode after verification. Both owned-file rename and recycling are disabled in this preview; commands return unsupported_platform before making any change. Legacy development receipt recovery preserves the file and journal if a move did not happen, rather than deleting an unpinned receipt. A completed legacy receipt can only archive metadata after checking the exact file identity and SHA-256.
- Linux snapshot restoration is disabled after review: SQLite and its journal open filenames rather than the held directory descriptors. The Windows path remains unchanged; until Linux writes can all be anchored safely, there is no restore destination created.
- Windows-specific tests remain Windows-specific. After integrating P11 into the Windows alpha.2 source baseline (`1d65d7f`), a local Windows run passed 124 Rust tests (8 intentionally ignored), 36 desktop Node tests, Rust formatting/clippy, TypeScript checking and renderer build. Windows CI must still be green on the integrated branch.
- The packager verifies the archived and extracted checksums, enumerates runtime licenses, and runs an extracted CLI import/check. Linux CI additionally runs a real packaged desktop and clipboard smoke under disposable Xvfb. It must not be interpreted as a native Wayland/Niri test.

## Remaining acceptance

A real native Wayland/Niri session must demonstrate picker, Unicode path import, connected-source disconnection, thumbnail and media viewing, file and pixel clipboard in both directions, outward drag, recoverable trash and restore using a disposable library. This cloud execution host refused the local X11 display socket, so no successful native compositor GUI result is claimed here. The CI X11 smoke and all Windows checks must also pass. Snapshot restore, closed-library hot-journal recovery and HEIC/HEIF Linux decoding remain explicitly unsupported, video thumbnails may use the placeholder, and all physical file rename/recycle remains disabled until safe staged moves, recovery and cross-device receipt behavior are established. These are not silently replaced by permanent deletion or byte modification.

The owner must explicitly accept the Linux candidate before any Linux release. No alpha version/tag, release archive, or public asset has been changed by this branch.
