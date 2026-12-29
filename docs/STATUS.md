# Current project status

**Windows x64 and Linux x86_64 alpha 0.1.0-alpha.3 is [published](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.3).** Windows accepted on 2026-12-23; Linux accepted on 2026-12-29. Published tag points to exact product build source `8990ae59016500fdb519e3f87317a92b59a53051`; packaging and CI follow-up merged via [PR #41](https://github.com/00NIN00/refshelf/pull/41) (`a73dc5763fbf67925dd613b210af46e2bdcc2f23`). All 13 final check runs passed. All five public assets were re-downloaded and their SHA-256 matched.

| Asset | SHA-256 |
| --- | --- |
| [Windows ZIP](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.3/RefShelf-0.1.0-alpha.3-windows-x64.zip) | `7624d2b7d53cf38bf1bfcddaf41c68b18b4c07facc28eadd503b0428f417eca9` |
| [Linux AppImage](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.3/RefShelf-0.1.0-alpha.3-linux-x64.AppImage) | `17d38821c912975a4c10120d3608627caf6f9b289cf79de173384cc994ffa27a` |
| [Linux tar.gz](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.3/RefShelf-0.1.0-alpha.3-linux-x64-preview.tar.gz) | `fdcd2d216baf703db1363670ff5229a05505e9576f2989fb8b8d851436131cbb` |

Unsigned portable prerelease. See [release notes](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.3), [Linux guide](en/linux-preview.md), [руководство Linux](ru/linux-preview.md). Broader compatibility and remaining platform limitations are tracked in #13; no claim of support for every desktop environment. Old releases remain intact.

## Previous published alpha.2 (historical)

**Windows x64 alpha 0.1.0-alpha.2 is [published](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2).** The exact archive was approved at G6 on 2026-12-23. [PR #39](https://github.com/00NIN00/refshelf/pull/39) merged the candidate source tree into main; its release tag points to the exact build source, rather than the squash-merge commit or this later documentation update.

| Published artifact | Value |
| --- | --- |
| Source commit | `9cd477550cfb8469160c4ad019c7f42cbb9fa981` |
| File | [RefShelf-0.1.0-alpha.2-windows-x64.zip](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.2/RefShelf-0.1.0-alpha.2-windows-x64.zip) |
| ZIP size | 164,849,414 bytes |
| Verified public download SHA-256 | `a85a57074c9ade39133f3705424e370256e6cb77e0682d5442f3da9275f0a6aa` |
| Detached checksum | [RefShelf-0.1.0-alpha.2-windows-x64.zip.sha256](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.2/RefShelf-0.1.0-alpha.2-windows-x64.zip.sha256) |
| Platform | Windows x64 portable, unsigned |

The source tree contains [PR #37](https://github.com/00NIN00/refshelf/pull/37) and [PR #38](https://github.com/00NIN00/refshelf/pull/38): desktop connected folders, smarter thumbnail scheduling, improved image signature handling, notification history controls, editable smart collections, and lower repeated-read I/O with estimated remaining time. [English release notes](en/windows-alpha2.md) · [Русские примечания к выпуску](ru/windows-alpha2.md).

After publication, the public ZIP was downloaded again; its SHA-256 and length match the approved local archive, and the downloaded detached checksum matches. The locally extracted archive passed all 179 payload checks, 46 component notice inventory, version/branding verification, and disposable library CLI and real Electron smoke. Local Windows tests passed: 124 Rust tests (8 intentionally ignored), 36 Node tests, typecheck, prototype verification and 15 focused renderer checks. All six PR #39 checks passed. Clean consumer Windows and broad third-party compatibility remain unverified. Linux/P11 is a separate subsequent development task; no Linux support is included in alpha.2.

## Previous published alpha.1 (historical)

[Release 0.1.0-alpha.1](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1), approved at G6, remains unchanged. It predates the new connected-folder desktop controls and direct smart-rule editing.

| Historical artifact | Value |
| --- | --- |
| Source commit | `8ca52e8f2ee3d731dac0ef0223b669bc1bfeec40` |
| File | [RefShelf-0.1.0-alpha.1-windows-x64.zip](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.1/RefShelf-0.1.0-alpha.1-windows-x64.zip) |
| Verified download SHA-256 | `819a9197fefa1268fbe1db67fb1a7f0e3c3a53858560df1490cbb4c452759fa5` |

[Historical alpha.1 engineering notes](WINDOWS-ALPHA-NOTES.md).

[Quick start](QUICKSTART.md) · [Release policy](RELEASES.md) · [Decision log](DECISIONS.md) · [Complete pre-publication status history](STATUS-HISTORY.md)
