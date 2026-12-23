# Security and data safety

**English** · [Русский](../ru/security.md) · [Documentation](index.md)

## Report a vulnerability privately

On the repository’s [Security page](https://github.com/00NIN00/refshelf/security), choose **Report a vulnerability** if available. If private reporting is unavailable, open a public issue requesting a private channel only. Do not disclose the vulnerability, reproduction steps or personal data in that issue.

In a private report, include the version or commit, Windows version, a minimal reproduction using synthetic files, and what should happen versus what happened. Do not send tokens, private media, library databases or full personal paths. For ordinary bugs, see [Contributing](contributing.md).

## Protect your files

- The [published Windows x64 alpha](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2) is portable and not Authenticode-signed by RefShelf. Do not bypass Windows protections. The HTML prototype is not a desktop release.
- Start with a separate test library and disposable copies of your media. Import copies source files; thumbnails do not overwrite originals.
- The checked-rename safeguard in current source builds supports only NTFS. The app refuses to rename files on FAT32, exFAT or unverified volumes before starting the file operation, because the file identifier used for recovery is not verified to remain stable. This does not change copying source files from or scanning connected folders on those volumes.
- Renaming a file in a connected folder renames the real external original. Rescan the folder if you have replaced, moved or reconnected it; check the displayed file path before confirming.
- Sending a file to the Windows Recycle Bin is a distinct, confirmed action. On a connected folder it can affect the real external original. In current source builds, this action is limited to local NTFS volumes that Windows reports as fixed media; removable, unknown or unsupported volumes are rejected before invoking the shell. Some USB drives report themselves as fixed, so this is not a guarantee of physical device health. RefShelf never retries with permanent deletion and requires a matching recycle receipt. Avoid moving or replacing files from other programs while a recycle operation is active.
- Catalog snapshots preserve metadata, not media files. Keep a separate copy of important media and test recovery on disposable data before relying on it.

See the [getting-started guide](getting-started.md) and [CLI guide](cli.md) for practical instructions.
