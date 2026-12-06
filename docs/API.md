# RefShelf — библиотека и CLI v1

Этап P02. Ядро `refshelf_core` и бинарник `refshelf` работают без Node.js, Electron и графической сессии.

## Rust API

- `Library::init(path: &Path) -> Result<Library, Error>` создаёт библиотеку в пустой или новой папке с существующей родительской папкой. Непустую папку отклоняет. Метаданные публикуются последними, поэтому прерванная инициализация до этого момента не открывается как готовая библиотека. Если публикация манифеста после публикации каталога завершилась ошибкой, команда возвращает `partial_init`. Сохраните исходную папку целиком и повторите `init` в новой пустой папке. Уже существующий `library.json` сохраняется без изменений.
- `Library::open(path: &Path) -> Result<Library, Error>` проверяет формат и принадлежность базы, выполняет зарегистрированные миграции и проверяет, нужен ли ежедневный снимок. Запись разрешается после проверки схемы в режиме чтения. Перед правкой версия и ID повторно проверяются под блокировкой SQLite.
- `Library::open_read_only(path: &Path) -> Result<Library, Error>` проверяет тот же формат, схему и ID без миграций, снимков и ротации. CLI `info` и `check` используют этот путь.
- `Library::info(&self) -> Result<LibraryInfo, Error>` читает ID, версии, ревизию и настройки.
- `Library::check(&self) -> Result<LibraryInfo, Error>` также выполняет `PRAGMA integrity_check` и `PRAGMA foreign_key_check`. Проверка относится к каталогу SQLite. Доступность физических медиа проверят будущие операции каталога.
- `Error::code() -> ErrorCode` пригоден для обработки в коде. `ErrorCode::as_str()` и `exit_code()` соответствуют таблице CLI. Версию JSON-контракта задаёт `API_VERSION`. Формат папки и версия SQL меняются независимо от него.

## Формат папки v1

| Путь | Содержимое |
| --- | --- |
| `library.json` | UTF-8 JSON с полями `format_version: 1` и `library_id`, 32 строчными шестнадцатеричными цифрами. ID создаёт SQLite через `randomblob(16)` |
| `catalog.sqlite` | SQLite с `application_id = 0x52465348` и `user_version = 1`. Таблица `library` хранит тот же ID, ревизию и JSON-объект настроек. При создании ревизия `0`, настройки `{}` |
| `media/` | Собственные файлы. `cards.own_path` содержит UTF-8 путь относительно корня библиотеки, например `media/2026/рисунок.png`. Разделитель `/`, сегменты `.` и `..`, пустые сегменты, обратная косая черта, двоеточие и NUL запрещены |
| `previews/`, `staging/` | Служебные папки для будущих превью и файловых операций |
| `backups/` | Согласованные снимки `catalog.sqlite` |

`cards` содержит независимый ID, поля разметки, медиа-сведения, собственный путь, текущий и архивный отпечатки, состояние и отдельную причину. Значения состояния `available`, `missing`, `source_unavailable`, `archived`. [Схема SQLite v1](../crates/core/src/schema.sql).

Закройте все клиенты перед переносом всей папки. ID хранится внутри, а собственные пути разрешаются от нового корня. Для активной библиотеки используйте локальную файловую систему. SQLite 3.54.1 встроена через rusqlite 0.43.0 и libsqlite3-sys 0.40.0. SQLite доступна в общественном достоянии, оба связующих крейта под MIT. Serde 1.0.229, serde_json 1.0.154 и tempfile 3.27.0 используют MIT или Apache-2.0. [SQLite Copyright](https://www.sqlite.org/copyright.html), [rusqlite](https://crates.io/crates/rusqlite), [libsqlite3-sys](https://crates.io/crates/libsqlite3-sys), [serde](https://crates.io/crates/serde), [serde_json](https://crates.io/crates/serde_json), [tempfile](https://crates.io/crates/tempfile). v1 использует журнал отката DELETE, чтобы проверка версии могла отказаться от открытия без создания WAL/SHM. Транзакция обслуживающей операции ждёт блокировку до двух секунд. [SQLite transactions](https://www.sqlite.org/lang_transaction.html).

## Снимки и миграции

Первое обслуживающее `Library::open` в новый день UTC при увеличении ревизии со времени последнего исправного снимка сохраняет актуальный каталог. Первый снимок создаётся после перехода ревизии выше нуля. День указывается числом суток с Unix epoch. Автоматические файлы `backups/daily-<library-id>-<day>-<revision>.sqlite` принадлежат ядру, которое хранит десять последних исправных снимков. В расписании и ротации учитываются снимки с подтверждённым ID библиотеки, соответствующей ревизией и успешной проверкой SQLite. Повреждённые или чужие файлы сохраняются. Если нужное имя уже занято, операция возвращает `backup_failed` и сохраняет существующий файл. При закрытой библиотеке работы по расписанию нет. Последующие операции записи должны увеличивать ревизию в своей транзакции.

Миграция сохраняет отдельный `backups/pre-migration-<library-id>-<from>-to-<to>-<suffix>.sqlite`. SQLite Backup API копирует согласованное состояние под блокировкой записи. Снимок проверяется и публикуется до миграции. Сами шаги, итоговая версия схемы и проверка целостности проходят в одной транзакции. При сбое миграция откатывается, снимок остаётся. Автоматическая ротация применима только к ежедневным файлам. Библиотеки v1 создаются сразу со схемой 1, поэтому миграций опубликованных схем ещё нет. Тест использует реальную SQLite v1 и намеренную ошибку SQL после изменения схемы и данных. [SQLite Backup API](https://www.sqlite.org/backup.html).

Снимки хранят только базу. Для копии самих оригиналов нужна полная папка. Команды восстановления, импорт, поиск, теги и коллекции, работа с источниками, GUI и системные интеграции относятся к дальнейшим этапам.

## Горячий журнал SQLite

`recovery_required` означает, что SQLite обнаружила журнал незавершённой транзакции и для чтения нужен откат. RefShelf сохраняет `catalog.sqlite` и `catalog.sqlite-journal` в исходной папке. Закройте все клиенты, скопируйте всю папку в отдельное место и оставьте каталог и журнал рядом с исходными именами. Для заведомо своей совместимой библиотеки v1 можно открыть **копию** на запись в SQLite, например из папки копии командой `sqlite3 -batch -bail catalog.sqlite "PRAGMA integrity_check;"`. Проверьте копию через `refshelf library check <path> --json` и сохраните оригинал. P02 сообщает ошибку, а откат выполняет внешний SQLite на копии. [Горячие журналы SQLite](https://www.sqlite.org/lockingv3.html#dealing_with_hot_journals).

## CLI v1

```text
refshelf library init <path> [--json]
refshelf library info <path> [--json]
refshelf library check <path> [--json]
```

Путь обязателен. Для относительного пути отсчёт идёт от текущей папки. При успехе с `--json` stdout содержит один JSON-объект, stderr пуст. Пример `info`:

```json
{
  "api_version": 1,
  "library_id": "d7584da27f3bc378c3a9c5e285e7e1ca",
  "format_version": 1,
  "schema_version": 1,
  "catalog_revision": 0,
  "settings": {}
}
```

`init` выдаёт ту же структуру, `check` дополнительно возвращает `"integrity": "ok"`. При ошибке stdout пуст. При `--json` на stderr выводится объект вида `{"error":{"code":"library_not_found","message":"Library manifest is missing"}}`. Текст `message` предназначен для человека, условие в скрипте следует строить по `code` или коду выхода. Без `--json` вывод и ошибки представлены обычным текстом.

| Код выхода | `error.code` |
| --- | --- |
| 0 | Успех |
| 2 | `usage` |
| 3 | `library_not_found`, `already_exists`, `partial_init` |
| 4 | `incompatible_format`, `newer_schema`, `unsupported_schema` |
| 5 | `invalid_catalog`, `integrity_failed` |
| 6 | `access_denied`, `no_space`, `busy`, `storage_error` |
| 7 | `migration_failed` |
| 8 | `backup_failed` |
| 9 | `recovery_required` |
