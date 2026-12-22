# RefShelf

[Русский](README.ru.md) · [Quick start](docs/QUICKSTART.md) · [Documentation](docs/README.md)

RefShelf is a local reference library for Windows. Collect photos, illustrations, GIFs and videos in one searchable grid. Tag a selection, mark favorites, or save a search as a smart collection that updates as you add references. The desktop app and CLI work with the same library.

## Download the Windows alpha

**[Download the portable ZIP (Windows x64)](https://github.com/00NIN00/refshelf/releases/download/v0.1.0-alpha.1/RefShelf-0.1.0-alpha.1-windows-x64.zip)** · [Release notes and checksum](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1)

Extract the **whole ZIP**, then run `RefShelf.exe`. No installer is needed. The alpha is unsigned. Keep a separate backup of important files; try it first with copies in a new library.

![RefShelf Windows alpha gallery, collections and selected-item inspector](docs/media/refshelf-alpha-gallery.png)

Actual Russian-language alpha interface. [See tag filtering in action](docs/media/refshelf-alpha-search.png). Demo media: [third-party notices](THIRD_PARTY_NOTICES.md).

## From folder to reference board

1. Create a library and import a few files. Import copies the originals. Connected folders index files in place; in this alpha they are managed through the [CLI](docs/API.md#p05--подключённые-папки-cli), not the desktop UI.
2. Select cards to add tags or notes. Make a manual collection for a project, or save a combination of filters as a smart collection.
3. Press **Space** for the original preview. Copy or drag references into another application; supported transfer formats depend on the receiving app.

The current interface is in Russian. Video playback and HEIC support depend on installed codecs. [Format and compatibility details](docs/WINDOWS-ALPHA-NOTES.md).

## Develop or automate

- [Build the app and contribute](CONTRIBUTING.md) · [Report a bug](https://github.com/00NIN00/refshelf/issues) · [Report a vulnerability privately](SECURITY.md)
- [Standalone CLI](docs/API.md) · [CLI workflows for agents](docs/CLI-AGENT-GUIDE.md) · [Portable RefShelf skill](skills/refshelf/SKILL.md)

[MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
