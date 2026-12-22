# RefShelf

**English** · [Русский](README.ru.md)

A local, open-source reference library for Windows. Keep images, GIFs and videos organized in one place, find them by tags, and take your references into the apps you already use.

## Download

**[Download RefShelf 0.1.0-alpha.1 for Windows x64](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.1/RefShelf-0.1.0-alpha.1-windows-x64.zip)**

[Release notes and checksum](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1)

Extract the entire ZIP and run `RefShelf.exe`. No installer is needed. This is an unsigned alpha; try it with copies in a separate library first.

![RefShelf gallery, collections and selected-item inspector](docs/media/refshelf-alpha-gallery.png)

## Features

- **Organize:** add tags, notes, favorites and manual collections. Save searches as smart collections.
- **Find:** search by filename or tag, combine AND/OR conditions and exclude tags.
- **Preview and share:** open media previews, copy or drag references into compatible Windows apps.
- **Automate:** use the standalone CLI and agent skill with the same local catalog. Connected folders can be indexed in place through the CLI; GUI source management is [planned](https://github.com/00NIN00/refshelf/issues/34).

[See tag filtering in action](docs/media/refshelf-alpha-search.png)

The current interface is in Russian. Video playback depends on codecs; some formats and external-app integrations have limits. [Compatibility and format details](docs/WINDOWS-ALPHA-NOTES.md).

## Documentation

| If you want to… | Read |
| --- | --- |
| Start using the app | [Quick start](docs/QUICKSTART.md) |
| Use RefShelf from a terminal or agent | [CLI guide for agents](docs/CLI-AGENT-GUIDE.md) · [RefShelf skill](skills/refshelf/SKILL.md) |
| Build or contribute to the application | [Contributing](CONTRIBUTING.md) |
| Explore the technical details | [Documentation index](docs/README.md) |

## Contributing

Bug reports and feature suggestions are welcome in [Issues](https://github.com/00NIN00/refshelf/issues). For security issues, use [private disclosure](SECURITY.md).

RefShelf is licensed under [MIT](LICENSE). Demo media and packaged dependencies have their own [third-party notices](THIRD_PARTY_NOTICES.md).
