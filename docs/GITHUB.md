# Repository maintenance · Сопровождение GitHub

RefShelf is an open-source project on [GitHub](https://github.com/00NIN00/refshelf), with [MIT-licensed code](../LICENSE) and separate [third-party notices](../THIRD_PARTY_NOTICES.md).

## Branches and checks

- Start small changes on a separate branch from an up-to-date main, and open a pull request. Protect main: no forced rewrites, no bypassing required checks, and resolve outstanding review threads before merging. Squash merge is the current convention.
- Automated checks validate the prototype, Rust core, Windows native probe, desktop and packaging as appropriate. The checked-in workflow files are the source for exact triggers and jobs. An older green run is not proof that the latest PR head passes. The prototype bundle is not the Windows application.
- Dependabot proposes updates; review the actual changes and run relevant checks before merging. GitHub Actions are pinned to full commit SHAs. Keep CI permissions minimal and do not add automatic release publication just because tests passed.
- Use only repository-specific access needed for the task. Do not include access tokens, private media, personal library databases or personal filesystem paths in public commits, issue reports or logs.

## Releases and history

- [First public Windows alpha](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1) was approved at G6, integrated by [PR #26](https://github.com/00NIN00/refshelf/pull/26), and its downloaded ZIP verified. Release tag points to exact build source, not a later documentation commit.
- [Windows alpha.2](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2) was approved and published on 2026-12-23, with source `9cd477550cfb8469160c4ad019c7f42cbb9fa981` from [PR #39](https://github.com/00NIN00/refshelf/pull/39) and changes in #37/#38. The original source commit is tagged, not the squash-merge commit. The publicly downloaded ZIP and checksum were verified. The previous alpha.1 archive remains unchanged. See [current artifact details](STATUS.md).
- [Issues #7–12](https://github.com/00NIN00/refshelf/issues?q=is%3Aissue+is%3Aclosed) were completed for the accepted Windows alpha; draft PR #24 was superseded. [Linux/Wayland #13](https://github.com/00NIN00/refshelf/issues/13) remains a separate future scope.
- Earlier development commits are preserved by the exact release tag and archive branches: [Windows alpha development](https://github.com/00NIN00/refshelf/tree/archive/windows-alpha-development) and [P07 exchange history](https://github.com/00NIN00/refshelf/tree/archive/p07-exchange-history). The former stage branches were cleaned up only after their histories were preserved. Do not remove archive refs while they hold unique history.
- The [release process](RELEASES.md), [decision log](DECISIONS.md), [project status](STATUS.md) and [pre-publication history](STATUS-HISTORY.md) are separate from everyday contribution instructions. Prior implementation details remain available in Git history.

See [Contributing](../CONTRIBUTING.md) and [Security](../SECURITY.md).