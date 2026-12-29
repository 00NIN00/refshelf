# RefShelf

**English** · [Русский](README.ru.md)

A local, open-source reference library for Windows and Linux. Keep images, GIFs and videos organized in one place, find them by tags, and take your references into the apps you already use.

## Download — 0.1.0-alpha.3

- **[Windows x64 (ZIP)](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.3/RefShelf-0.1.0-alpha.3-windows-x64.zip)** — extract the entire ZIP and run `RefShelf.exe`.
- **[Linux x86_64 (AppImage)](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.3/RefShelf-0.1.0-alpha.3-linux-x64.AppImage)** — make executable with `chmod +x` and run; [tar.gz fallback](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.3/RefShelf-0.1.0-alpha.3-linux-x64-preview.tar.gz).

[Official release, checksums and changes](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.3) · [Linux guide](docs/en/linux-preview.md)

These are unsigned portable alpha builds. Keep backups and try copies in a separate library first. Linux targets x86_64 glibc desktops (Ubuntu 22.04 baseline, Arch/Wayland priority); not every distribution or compositor is verified. For file/pixel clipboard use `wl-clipboard` on Wayland or `xclip` on X11.

![RefShelf gallery, collections and selected-item inspector](docs/media/refshelf-alpha-gallery.png)

## Features

- **Organize:** add tags, notes, favorites and manual collections. Create and edit saved search rules as smart collections.
- **Find:** search by filename or tag, combine AND/OR conditions and exclude tags.
- **Preview and share:** open media previews, copy or drag references into compatible Windows and Linux apps.
- **Automate:** use the standalone CLI and agent skill with the same local catalog. Connect existing folders directly in the desktop app or CLI to index files in place.

[See tag filtering in action](docs/media/refshelf-alpha-search.png)

The current interface is in Russian. Video playback depends on codecs; some formats and external-app integrations have limits. [Compatibility and format details](docs/en/formats.md).

## Documentation

| If you want to… | Read |
| --- | --- |
| Start using the app | [Quick start](docs/en/getting-started.md) |
| Use RefShelf from a terminal or agent | [CLI guide for agents](docs/en/cli.md) · [RefShelf skill](docs/en/agent-skill.md) |
| Build or contribute to the application | [Contributing](docs/en/contributing.md) |
| Explore the technical details | [Documentation index](docs/en/index.md) |

## Contributing

Bug reports and feature suggestions are welcome in [Issues](https://github.com/00NIN00/refshelf/issues). For security issues, use [private disclosure](docs/en/security.md).

RefShelf is open source under MIT. [License and third-party notices](docs/en/licenses.md).
