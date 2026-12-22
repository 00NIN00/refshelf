# Contributing · Участие

Bug reports, documentation fixes and small pull requests are welcome. Use [GitHub Issues](https://github.com/00NIN00/refshelf/issues) to report or discuss an issue. For user instructions, see [Quick start](docs/QUICKSTART.md); for vulnerabilities, follow [private disclosure](SECURITY.md).

Баги, правки документации и небольшие PR приветствуются. Укажите версию или коммит, шаги воспроизведения, ожидаемое и фактическое поведение. Для воспроизведения используйте пустую библиотеку и синтетические файлы; не прикладывайте личные медиа, SQLite-каталоги, токены или полные личные пути.

## Submit a change · Предложить изменение

1. Start from the branch relevant to the change; the default branch may not yet include every desktop feature. For broad changes, discuss the scope in an issue before implementing.
2. Read [SPEC](SPEC.md), [AGENTS](AGENTS.md) and [project status](docs/STATUS.md). Keep the PR small and state what changed, how you tested it, and what's still unverified.
3. Use synthetic media or the existing [licensed samples](THIRD_PARTY_NOTICES.md). Don't add personal libraries, caches, binaries, or large generated test sets. For any new sample, add its author, source and license to `work/credits.json` and the notices.
4. Wait for checks and any required maintainer review. Do not rewrite published history or treat CI as approval to release.

## Windows desktop

Use Node.js 24.x, Git, Rustup, MSVC Build Tools and the Windows SDK. From the root of a checkout containing `apps/desktop`:

```powershell
cargo build --locked -p refshelf
cd apps/desktop
npm ci --ignore-scripts
node node_modules/electron/install.js
npm run build
npm start
```

The Electron install script downloads the pinned runtime. For renderer and bridge checks without opening the app, after `npm ci --ignore-scripts` run `npm test`, `npm run typecheck` and `npm run build` inside `apps/desktop`. Use a separate blank library for manual testing. Rust checks are documented in [rust-core.yml](.github/workflows/rust-core.yml). The prototype's `npm run verify` runs separately from the repository root and uses Microsoft Edge.

Локальные проверки desktop не заменяют проверку чистой Windows и системного обмена. Результаты замеров на виртуальных записях не подтверждают дисковый импорт такого же объёма. Код и документация под [MIT](LICENSE); отдельный CLA не используется.
