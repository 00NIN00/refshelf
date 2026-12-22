# Working on RefShelf

Start with [current status](docs/STATUS.md), [product specification](SPEC.md), [decisions](docs/DECISIONS.md) and [contributor instructions](CONTRIBUTING.md). For CLI automation use the [portable skill](skills/refshelf/SKILL.md).

- G6 accepted the published Windows alpha **only**. Do not treat maintenance or green CI as authorization for another release, a tag, a new product phase or Linux support.
- Preserve the Rust core/CLI and desktop boundary, local-first storage, original-file integrity, explicit destructive actions, and the agreed interactions. See the [previous detailed project instructions](docs/AGENTS-HISTORY.md) and [phase plan](docs/superpowers/plans/2026-11-30-refshelf.md) for historical decisions.
- Use isolated temporary libraries and synthetic or licensed fixtures for testing. Do not test against personal media, shared clipboard or live user libraries, or commit generated packages and machine-local paths.
- Keep changes scoped, document decisions and run checks relevant to changed behavior. Avoid repeating equivalent checks or asking the owner to perform engineering checks; ask for UX decisions or real blockers. Never overwrite work by other contributors or rewrite shared history. See [engineering workflow](docs/ORCHESTRATION.md).
- Maintain public documentation as paired English/Russian pages in `docs/en/` and `docs/ru/`. Update both languages together with equivalent structure, claims, command examples and language-correct links. Keep language switches at the top; avoid mixed-language headings. Historical source records, canonical skill and original license texts remain single authoritative files.
