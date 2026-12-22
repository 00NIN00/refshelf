# RefShelf

**Local media library for Windows.** Import reference images, GIFs and videos, add tags, and find them again with search, filters and collections. The desktop app and standalone CLI use the same local catalog. The current interface is in Russian.

**Windows x64 alpha is in preparation, not published.** A development checkout and private test packages are not public downloads. Published builds, when available, will appear under [GitHub Releases](https://github.com/00NIN00/refshelf/releases). The standalone HTML prototype is a design preview, not the desktop app.

[Quick start · Быстрый старт](docs/QUICKSTART.md) · [Contributing · Участие](CONTRIBUTING.md) · [Release preparation](docs/RELEASES.md) · [Status](docs/STATUS.md)

## По-русски

RefShelf хранит медиатеку на вашем компьютере. В настольном приложении можно импортировать файлы, назначать теги, искать, создавать ручные и умные коллекции и переносить оригиналы в другие приложения Windows. **Публичная Windows x64 alpha ещё не опубликована.** Начните с [краткой инструкции](docs/QUICKSTART.md) и отдельной тестовой папки.

## Build from source · Сборка из исходников

On Windows, use a checkout containing `apps/desktop`. Follow the [desktop build and test steps](CONTRIBUTING.md#windows-desktop); they require Node.js 24, Rustup, MSVC Build Tools and Windows SDK. To try the standalone CLI or manage connected sources and recovery, see the [CLI guide and media checks](docs/API.md).

To open only the design prototype:

```powershell
npm run build
npm start
```

Open `http://127.0.0.1:4173/`. This browser demo does not save a desktop media library. Its prototype bundle and the Windows package are built separately.

## Help and license · Обратная связь и лицензия

Use [GitHub Issues](https://github.com/00NIN00/refshelf/issues) for bugs and suggestions; use [private disclosure](SECURITY.md) for security issues. The code and documentation are [MIT](LICENSE). Sample media and packaged dependencies retain their own licenses; see [third-party notices](THIRD_PARTY_NOTICES.md) and the notices inside the relevant package.

## Acknowledgements · Благодарности

RefShelf создан и поддерживается [00NIN00](https://github.com/00NIN00). OpenAI Codex и ChatGPT Dot помогали с кодом, тестами и документацией. Решения по проекту и выпускам остаются за автором.
