# Project status and roadmap

**English** · [Русский](../ru/project.md) · [Documentation](index.md)

## Available today

[RefShelf 0.1.0-alpha.1](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1) is the published portable, unsigned Windows x64 alpha. It includes the local media library, import and duplicate detection, tags, favorites, notes, manual and smart collections, search, preview, and media exchange with compatible Windows apps. It is not a stable release or a guarantee for every file format or recipient app. The release page contains the downloadable ZIP and its checksum.

Use the [getting-started guide](getting-started.md) and [format reference](formats.md) before testing. Connected folders, catalog snapshots, and recovery are currently managed through the [CLI](cli.md); snapshots do not back up the media files.

## Planned work, not part of this alpha

| Area | Open task |
| --- | --- |
| Compatibility | [Verify codecs on a clean Windows environment (#27)](https://github.com/00NIN00/refshelf/issues/27) |
| Accessibility | [Complete keyboard-only workflows and focus recovery (#28)](https://github.com/00NIN00/refshelf/issues/28) |
| Smart collections | [Create and edit rules directly (#29)](https://github.com/00NIN00/refshelf/issues/29) |
| Interface maintenance | [Consolidate desktop UI components and theme tokens (#30)](https://github.com/00NIN00/refshelf/issues/30) |
| Interaction polish | [Improve interaction feedback and support reduced motion (#31)](https://github.com/00NIN00/refshelf/issues/31) |
| Extension design | [Define a three-level extension architecture (#32)](https://github.com/00NIN00/refshelf/issues/32) |
| Connected folders | [Manage connected folders directly in the desktop app (#34)](https://github.com/00NIN00/refshelf/issues/34) |

[Linux/Wayland (#13)](https://github.com/00NIN00/refshelf/issues/13) is separate future work, not a supported platform for the published alpha. The issue tracker records proposals and priorities; it is not a release schedule. See [Contributing](contributing.md) if you would like to help.

## Original technical records

These are source records, not user guides. They include production decisions and historical candidates that are not public downloads.

- [Status and exact artifact](../STATUS.md), [decision log](../DECISIONS.md), and [pre-publication history](../STATUS-HISTORY.md).
- [Product specification](../../SPEC.md), [repository maintenance notes](../GITHUB.md), and [release policy](../RELEASES.md).
