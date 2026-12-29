# Project status and roadmap

**English** · [Русский](../ru/project.md) · [Documentation](index.md)

## Available today

[RefShelf 0.1.0-alpha.3](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.3) is the published unsigned portable alpha for Windows x64 and Linux x86_64. Downloads: Windows ZIP and Linux AppImage/tar.gz, with SHA-256 files. The local media library, CLI, tags, collections and media exchange remain available within documented platform limits. This is not a stable release.

Use the [getting-started guide](getting-started.md) and [format reference](formats.md) before testing. Alpha.2 includes desktop connected-folder management, editable smart rules, improved previews and import progress, and bulk read notifications; see the [release notes](windows-alpha2.md). Manage sources in the desktop app or the [CLI](cli.md). Catalog snapshots and recovery use the CLI; snapshots do not back up media files.

## Planned work, not part of this alpha

| Area | Open task |
| --- | --- |
| Compatibility | [Verify codecs on a clean Windows environment (#27)](https://github.com/00NIN00/refshelf/issues/27) |
| Accessibility | [Complete keyboard-only workflows and focus recovery (#28)](https://github.com/00NIN00/refshelf/issues/28) |
| Interface maintenance | [Consolidate desktop UI components and theme tokens (#30)](https://github.com/00NIN00/refshelf/issues/30) |
| Interaction polish | [Improve interaction feedback and support reduced motion (#31)](https://github.com/00NIN00/refshelf/issues/31) |
| Extension design | [Define a three-level extension architecture (#32)](https://github.com/00NIN00/refshelf/issues/32) |

[Linux/Wayland (#13)](https://github.com/00NIN00/refshelf/issues/13) is available in alpha.3; see the [Linux guide](linux-preview.md). Broader desktop compatibility remains open. See [Contributing](contributing.md) if you would like to help.

## Original technical records

These are source records, not user guides. They include production decisions and historical candidates that are not public downloads.

- [Status and exact artifact](../STATUS.md), [decision log](../DECISIONS.md), and [pre-publication history](../STATUS-HISTORY.md).
- [Product specification](../../SPEC.md), [repository maintenance notes](../GITHUB.md), and [release policy](../RELEASES.md).
