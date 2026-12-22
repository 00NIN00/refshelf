# RefShelf

A local media library for collecting, tagging, finding and reusing images, GIFs and video. **Pre-alpha:** the Windows desktop client is available from source in the desktop feature branches. The default branch may lag behind them.

Rust-ядро и SQLite поддерживают создание, проверку и восстановление библиотеки. CLI импортирует оригиналы, пропускает дубли, читает карточки и переименовывает основные файлы. P04 добавляет теги, ручные/умные коллекции и единый поиск AND/OR/NOT. [Готовая ручная проверка G2](docs/G2-CHECK.md) не требует SQL или установки Rust у владельца. Продуктовые решения находятся в [контексте проекта](outputs/PRODUCT.md), оформление — в [описании дизайна](work/DESIGN.md).

Для будущей разработки подготовлены [техническое задание](SPEC.md), [словарь](CONTEXT.md) и [отчёт проверки](docs/REVIEW-2026-11-27.md). Исходные восемь вопросов согласованы; в первую версию входит HEIC/HEIF. Проверки импорта используют закреплённые декодеры на Windows. Windows-обмен реализован в ветке P07. Упаковка внешних декодеров и нагрузочные проверки — отдельные задачи.

[План, модели и твои проверки](docs/superpowers/plans/2026-11-30-refshelf.md) · [Состояние и следующий шаг](docs/STATUS.md) · [GitHub и задачи](docs/GITHUB.md) · [Участие](CONTRIBUTING.md) · [Релизы](docs/RELEASES.md)

## Попробовать настольное приложение

Для разработки под Windows возьмите ветку с каталогом `apps/desktop`, например [codex/p07-exchange](https://github.com/00NIN00/refshelf/tree/codex/p07-exchange), и следуйте [инструкции запуска](CONTRIBUTING.md#desktop-на-windows). Используйте пустую тестовую библиотеку. [Приватная portable-сборка](docs/P07-WINDOWS-PORTABLE.md) предназначена для проверки и не является публичным установщиком. Опубликованные версии, когда они появятся, ищите только в [GitHub Releases](https://github.com/00NIN00/refshelf/releases).

## Собрать и попробовать CLI

На Windows нужны Rustup и MSVC Build Tools с Windows SDK. Проект фиксирует Rust 1.100.1, rustfmt и Clippy. Из корня репозитория в PowerShell:

```powershell
cargo build --locked -p refshelf
$demo = Join-Path ([System.IO.Path]::GetTempPath()) "refshelf-$([guid]::NewGuid())"
$refshelf = '.\target\debug\refshelf.exe'
& $refshelf library init $demo --json
& $refshelf library info $demo
& $refshelf library check $demo --json
$import = & $refshelf import $demo work/assets/orbit.gif work/assets/orbit.gif --json | ConvertFrom-Json
$id = $import.added[0].id
& $refshelf item rename $demo $id 'Референс 🦉' --json
& $refshelf item info $demo $id --json
```

`info` и `check` читают библиотеку без изменения файлов и снимков. При `recovery_required` закройте клиенты и выполните `refshelf library recover <source> <new-destination> --json` на Windows. Откат выполняется в новой проверенной копии библиотеки. [Формат библиотеки, JSON и коды ошибок](docs/API.md).

JPEG/JFIF, PNG, GIF и WebP используют декодеры WIC. Для HEIC/HEIF укажите `--heif-directory` с доверенными DLL, для MP4/WebM укажите `--ffmpeg` с абсолютным путём к доверенному exe. CLI также ищет эти зависимости рядом со своим exe. [Матрица форматов и проверок](docs/API.md#проверка-медиа-на-windows).

Проверки Rust:

```powershell
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

## Открыть прототип

После сборки откройте `outputs/index.html` в современном браузере. Медиа встроены в HTML; для просмотра готового файла интернет и зависимости не нужны. Сгенерированный HTML не хранится в Git.

Локальный просмотр:

```powershell
git clone https://github.com/00NIN00/refshelf.git
cd refshelf
npm run build
npm start
```

Адрес: `http://127.0.0.1:4173/`. Сервер слушает только этот компьютер.

## Исходники и сборка

- `work/prototype.html` — текущий исходник интерфейса.
- `work/assets/` — демонстрационные фото, GIF и видео.
- `work/asset-metadata.json`, `work/credits.json` — метаданные и сведения об источниках.
- `work/build.cjs` — сборка автономного файла `outputs/index.html`.
- Локальные снимки экрана, результаты проверок и прежние вспомогательные скрипты сохраняются на компьютере и исключены из Git.

```powershell
npm run build
```

Для запуска сервера и сборки нужен Node.js 24. В них используются только встроенные модули Node.js.

## Проверки

Проверки используют установленный Microsoft Edge и Playwright из публичного npm. Версии закреплены в `package-lock.json`; зависимости не копируются в Git.

Полная проверка сама собирает HTML и запускает отдельный сервер на случайном локальном порту. Существующий просмотр на 4173 не прерывается:

```powershell
npm ci --ignore-scripts
npm run verify
```

Скрипты генерации демоанимаций и чтения метаданных (`work/*.py`) дополнительно требуют Python с Pillow. Для обычной сборки они не нужны: готовые медиа и метаданные уже находятся в проекте.

`npm run check` проверяет документы, атрибуцию и кандидатов публикации. `npm test` сохраняет прежний запуск браузерных сценариев при уже работающем сервере на 4173. `npm run bundle:prototype` создаёт `dist/refshelf-prototype/` с автономным HTML, лицензиями и SHA-256. Workflow **Prototype bundle (not desktop)** собирает пакет для PR, а после слияния доступен также вручную с main; состояние подготовки указано в [статусе](docs/STATUS.md). Это прототип интерфейса, не Windows-приложение.

## Ограничения

В HTML-прототипе импортированные файлы временные и исчезают после перезагрузки страницы. CLI хранит оригиналы в папке библиотеки. Теги, коллекции и поиск работают через CLI. Синхронизация папок, системное копирование и desktop-приложение относятся к следующим этапам. G2 принимает владелец, P05 пока не разрешён.

Нагрузочные каталоги запланированы как виртуальные карточки в RAM; реальные операции — на небольшом наборе. Массовое создание 100 000 физических файлов исключено.

## Системные пробы P01

Системные эксперименты P01 описаны в [матрице возможностей Windows](docs/native-capabilities.md). Это отдельные пробы Rust/Win32 и OLE, не библиотечный CLI и не desktop-приложение. Их CI компилирует код и выполняет unit-тесты; реальные интеграции подтверждаются отдельно.

## Лицензия

Код и документация — [MIT](LICENSE). У фотографий и видео отдельные лицензии с атрибуцией в [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Не объявляйте всё содержимое демобиблиотеки материалами под MIT.
