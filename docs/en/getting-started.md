# Get started on Windows

**English** · [Русский](../ru/getting-started.md) · [Documentation](index.md)

## Download and verify

1. Download `RefShelf-0.1.0-alpha.1-windows-x64.zip` and its matching `.sha256` from the [official release](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1). This is the portable Windows x64 alpha, not an installer. Node.js and Rust are not needed to run it.
2. Open PowerShell in the download folder and run:

   ```powershell
   Get-FileHash -Algorithm SHA256 -LiteralPath '.\RefShelf-0.1.0-alpha.1-windows-x64.zip'
   ```

   Compare the entire result with the release checksum: `819a9197fefa1268fbe1db67fb1a7f0e3c3a53858560df1490cbb4c452759fa5`. Do not open a mismatched archive. The checksum identifies the bytes, not the publisher.
3. Extract **everything** into a writable folder and run `RefShelf.exe` there. Keep its supporting files together. The build is unsigned. If Windows or organizational policy blocks it, stop; do not disable protections. See [security](security.md).

For the next Windows build, see [0.1.0-alpha.2 candidate notes](windows-alpha2.md). This guide currently links to the last published archive.

## Make a small test library

The interface is in Russian. Choose **Создать библиотеку** (Create library) and a new empty folder separate from your originals. For an existing RefShelf folder choose **Открыть библиотеку** (Open library).

Choose **＋ Импорт** (Import), select a few test files, optionally assign tags or a manual collection, then press **Добавить** (Add). Import copies originals; identical content is reported as a duplicate. Select a card, choose **Добавить тег** (Add tag) in the inspector, then find it with **Поиск файлов и тегов** (Search files and tags). Double-click or press **Space** for the full preview.

### Smart collections

In the published 0.1.0-alpha.1 ZIP, **＋** beside **Умные коллекции** (Smart collections) saves the current search. In a build that includes the rule editor, **＋** opens a blank rule and the bookmark beside Search starts from the effective search conditions. To change a saved rule, select **…** beside the collection in the left sidebar, then **Изменить правило** (Edit rule). Choose included and excluded tags and any other conditions. The count shows how many files match the draft. Only **Сохранить** (Save) changes the collection; **Отмена** (Cancel) keeps its previous rule. Matching files join smart collections automatically; manually add files only to manual collections. Existing rules keep their original exclusion logic.

| Outside a text field | Result |
| --- | --- |
| Ctrl+V or drop files into the grid | Prepare an import. |
| Ctrl+click | Add or remove a card from the selection. |
| Ctrl+C | Copy selected originals as files. |
| Ctrl+Shift+C | Copy pixels of the active supported still, or a whole GIF/video file rather than one frame. |
| Drag cards into another app | Transfer the selected originals without moving them. Receiver support varies. |
| Ctrl+drag onto a manual collection | Add membership without copying the file. **Добавить файлы** (Add files) also works. |

## Connect an existing folder

The published 0.1.0-alpha.1 ZIP connects folders through the [CLI](cli.md). In a build that includes the connected-folder interface, open **Подключённые папки** (Connected folders) in the sidebar and choose **Подключить папку** (Connect folder). This indexes files where they are, without copying or moving them. Use **Импорт** (Import) when you want a separate library copy.

You can rescan one folder or all connected folders and review warnings and failures. The progress bar fills as files are checked once their number is known. Discovery is indeterminate; for multiple folders, the bar tracks the current folder rather than an estimated overall percentage. Folder availability reflects the last check, not live monitoring. Disconnecting a folder leaves its originals alone. Cards with no other usable copy may disappear from search, but their metadata stays in the catalog.

In builds that include estimated remaining time, import and folder-scan progress show a rough duration only when the observed work rate supports it. While discovering files, an estimate is unavailable. A folder scan estimates the current folder rather than all remaining folders. Slow drives may take longer, especially for large files and decoding; the estimate can change.

## Read notifications

In builds that include the bulk action, open **Уведомления** (Notifications) and choose **Прочитать все** (Mark all as read). It marks the unread notifications already shown in the panel without deleting their history. New notifications that arrive during the action stay unread. This action is not in the published 0.1.0-alpha.1 ZIP.

## Protect your originals

**В системную корзину** (Move to Recycle Bin) affects the actual file, even an external original. To remove an item from a collection, remove its membership instead. For a full backup, close RefShelf and copy the library folder to a separate location; back up connected external folders separately. A catalog snapshot contains metadata, not media.

Use the [bundled CLI](cli.md) to create and restore snapshots. Restore a snapshot into a **new, nonexistent** folder and check it before changing the old library. After a lost connection, **Открыть снова** (Reopen) reconnects without replaying writes: check the last change before repeating it. See [supported formats](formats.md) before importing videos or HEIC.
