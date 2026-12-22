# Contributing to RefShelf

**English** · [Русский](../ru/contributing.md) · [Documentation](index.md)

Bug reports, documentation fixes and small pull requests are welcome. Use [GitHub Issues](https://github.com/00NIN00/refshelf/issues) for ordinary bugs and proposals; follow [private disclosure](security.md) for security issues. For app usage, start with the [getting-started guide](getting-started.md).

## Report a bug or propose a change

- For bugs, include the RefShelf version or commit, Windows version and architecture, steps to reproduce, and expected versus actual behavior. Start with a blank library and synthetic files. Remove personal data, complete local paths and secrets from logs and screenshots; never upload your real library database or private media.
- For proposals, describe what you are trying to do and what would make it easier. Discuss the scope of broad changes before implementing them.
- Use a separate branch from an up-to-date `main` unless a maintainer identifies a different base. Keep the pull request small. Explain what changed, which checks ran, what passed, and what you could not verify. Do not force-rewrite published history. Passing checks do not authorize a release.

## Build the Windows desktop app

Install Git, Node.js 24.x, Rustup, the MSVC C++ Build Tools, and a Windows SDK. Rustup reads the pinned Rust toolchain from `rust-toolchain.toml`. From the repository root in PowerShell:

~~~powershell
cargo build --locked -p refshelf
Set-Location apps/desktop
npm ci --ignore-scripts
node node_modules/electron/install.js
npm run build
npm start
~~~

The explicit Electron install downloads the pinned runtime. The development app uses the debug CLI you built in the first step. Use a disposable library for manual tests. For running CLI commands separately, see the [CLI guide](cli.md).

## Check the pieces you changed

- **Rust core or CLI:** from the repository root, run `cargo fmt --all --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `cargo test --locked --workspace`. See the [Rust workflow](../../.github/workflows/rust-core.yml).
- **Desktop:** after the locked npm install in `apps/desktop`, run `npm test`, `npm run typecheck`, and `npm run build` there. For browser-driven regression tests, see the [desktop workflow](../../.github/workflows/desktop.yml). The prototype’s `npm run verify` runs separately from the repository root using Microsoft Edge; it is not a desktop test.
- **File or OS integration:** test the affected workflow with isolated test data and report the exact Windows setup. Local tests do not prove compatibility on a clean Windows installation or in every recipient app. Synthetic catalog benchmarks do not prove real-media disk import performance.

Use synthetic media or [licensed samples](licenses.md). Do not commit personal media or databases, caches, binaries, or large generated fixtures. For a new third-party sample, record its author, source, and license in [the asset credits](../../work/credits.json) and [the notices](../../THIRD_PARTY_NOTICES.md).

The project uses the [MIT license](../../LICENSE), with separate terms for third-party materials. There is no separate contributor license agreement. For repository-specific engineering constraints, see the [checkout rules](../../AGENTS.md).

## Documentation changes

When changing a user-facing guide, update both its English and Russian pages in the same pull request. Keep their structure, commands, technical facts and internal links equivalent; use the language switch at the top. Do not mix languages inside headings. Keep original license texts, historical records and the executable skill as single canonical sources.
