# Quick start · Быстрый старт

[English version](en/getting-started.md) · [Русская версия](ru/getting-started.md)

Download the [Windows x64 alpha](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2), verify the ZIP checksum, extract the **whole** archive and run `RefShelf.exe`. Check with `Get-FileHash -Algorithm SHA256 -LiteralPath path-to-downloaded.zip` in PowerShell. This build is unsigned; do not disable Windows protections.

Скачайте архив со страницы релиза, сверьте SHA-256, распакуйте целиком и запустите RefShelf.exe. Начните с тестовой библиотеки.

## First library · Первая библиотека

1. **Создать библиотеку** (Create library): choose a new, empty folder, separate from your existing media. **Открыть библиотеку** (Open library) reopens a RefShelf folder.
2. **＋ Импорт** (Import): add a few copies of test files. In **Импорт медиа** (Import media), optionally choose tags or a manual collection, then press **Добавить** (Add). The library stores copies; importing does not move your source files. Identical originals are reported as duplicates.
3. Select a card. Use **Добавить тег** (Add tag) in the right pane, then try **Поиск файлов и тегов** (Search files and tags). Double-click or press **Space** to open the full preview. Use **＋** next to **Умные коллекции** (Smart collections) to create a blank rule or use the bookmark beside Search to start with the current query. In the collection’s **…** menu, select **Изменить правило** (Edit rule).

Для первого запуска хватит трёх действий: создайте пустую библиотеку, импортируйте несколько тестовых файлов и добавьте тег к одной карточке. Затем найдите карточку по тегу и откройте её пробелом. Для важной медиатеки сначала сделайте отдельную копию.

## Copy and drag · Копирование и перетаскивание

Outside text fields:

| Gesture · Действие | Result · Что происходит |
| --- | --- |
| `Ctrl+V`, or drop files into the grid | Opens import preparation. · Открывает подготовку импорта. |
| `Ctrl+C` | Copies the selected originals as files. · Копирует выделенные оригиналы как файлы. |
| `Ctrl+Shift+C` | Copies pixels of the active supported still image, or the whole GIF/video as a file, not a frame. · Копирует пиксели активного изображения либо GIF/видео целиком. |
| Drag a card to another program | Exports its original, or the group of selected originals. RefShelf does not move them. · Передаёт оригинал или выделенную группу; RefShelf не перемещает файлы. |
| Hold `Ctrl` and drag a card onto a **manual** collection | Adds a membership, not another file. Alternatively, use **Добавить файлы** (Add files) in that collection. · Добавляет в ручную коллекцию; можно также нажать **Добавить файлы**. |
| `Ctrl`+click | Toggles selection, without moving or copying anything. · Меняет выделение. |

What can be pasted or dropped depends on the source and receiving application. Compatibility is not guaranteed for every app.

## CLI: первые команды в PowerShell

Откройте PowerShell в распакованной папке приложения. В её корне `RefShelf.exe` открывает окно, а `resources\refshelf.exe` принимает команды. Эти команды не добавляют и не удаляют файлы; в последней подставьте путь к **уже созданной библиотеке RefShelf**, а не к произвольной папке с фотографиями.

```powershell
$cli = '.\resources\refshelf.exe'
& $cli --help
& $cli --version
& $cli library info 'C:\path\Library' --json
```

Команды импорта, поиска, тегов и резервных копий — в [справочнике CLI](API.md). Для автоматизации см. [сценарий работы агента](CLI-AGENT-GUIDE.md).

## Protect your originals · Сохранность файлов

- **В системную корзину** (Move to Recycle Bin) affects the actual file, including an external original from a connected folder. It is not the same as removing a tag or collection membership. RefShelf does not silently fall back to permanent deletion.
- Automatic catalog snapshots preserve **metadata**, not media backups. For a full backup, close RefShelf and copy the library folder to a separate location; keep separate backups of any connected external sources. Connected folders can be managed directly in the desktop app or through the standalone CLI. The CLI lists snapshots and restores to a **new folder**. See [CLI guide](API.md); don't experiment on your only copy.
- If a connection is lost, **Открыть заново** (Reopen) reconnects without replaying previous changes. Check whether the last action completed before retrying it. **Полная проверка видео** (Full video check) needs a compatible FFmpeg; the faster default is not a playback guarantee.

Корзина затрагивает настоящий файл. Снимки каталога сохраняют разметку, а не все оригиналы. Храните отдельную копию своей медиатеки и внешних папок.

To list catalog snapshots and recover one after closing RefShelf, open PowerShell in the extracted package folder. Substitute your own paths and choose a destination that does not exist:

```powershell
& '.\resources\refshelf.exe' backup list 'C:\path\Library'
& '.\resources\refshelf.exe' backup restore 'C:\path\Library' 'snapshot-name-from-list' 'C:\path\RecoveredLibrary'
```

Open the new folder in RefShelf and verify the result before changing the old library. Restoration uses available matching originals; missing files are not recreated from metadata. For an interrupted database transaction, follow the separate `library recover` procedure in the [CLI guide](API.md).

See [current release notes](en/windows-alpha2.md), [formats and limitations](en/formats.md) and [verified build evidence](STATUS.md).
