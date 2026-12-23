# Current project status

**Windows x64 alpha 0.1.0-alpha.1 is [published](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1).** G6 was accepted for this exact archive. PR [#26](https://github.com/00NIN00/refshelf/pull/26) merged the desktop work into `main`.

| Published artifact | Value |
| --- | --- |
| Source commit | `8ca52e8f2ee3d731dac0ef0223b669bc1bfeec40` |
| File | [RefShelf-0.1.0-alpha.1-windows-x64.zip](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.1/RefShelf-0.1.0-alpha.1-windows-x64.zip) |
| Verified download SHA-256 | `819a9197fefa1268fbe1db67fb1a7f0e3c3a53858560df1490cbb4c452759fa5` |

This is an unsigned portable build, not a stable release. See [format and environment limitations](WINDOWS-ALPHA-NOTES.md).

## Windows alpha.2 candidate

The next Windows-only candidate includes [PR #37](https://github.com/00NIN00/refshelf/pull/37) and [PR #38](https://github.com/00NIN00/refshelf/pull/38): desktop connected folders, smarter thumbnail scheduling, improved image signature handling, notification history controls, editable smart collections, and lower repeated-read I/O with estimated remaining time. The owner accepted this scope and, on 2026-12-23, selected the separate Windows release. The owner selected a separate Windows release before Linux.

[English candidate notes](en/windows-alpha2.md) · [Русские примечания к выпуску](ru/windows-alpha2.md)

The candidate must still be packaged, checked against its exact SHA-256 and source commit, and pass the release gate in [RELEASES.md](RELEASES.md). The published alpha.1 remains a separate artifact. Linux/P11 is separate subsequent work and not included in the Windows ZIP.

[Quick start](QUICKSTART.md) · [Release policy](RELEASES.md) · [Decision log](DECISIONS.md) · [Complete pre-publication status history](STATUS-HISTORY.md)
