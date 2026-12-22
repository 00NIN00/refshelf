# RefShelf 0.1.0-alpha.1 · Windows draft release notes

**Preparation only / Черновик.** This is not a published release. The exact build, final notes and archive must be accepted at G6 before publication.

## What it does · Что работает в приложении

- Import media into a local library, recognize identical files, and add tags, favorites, notes, manual and smart collections.
- Search, sort and preview a library without opening originals for each grid card.
- Copy selected originals or an active image’s pixels, and transfer media between RefShelf and compatible Windows apps without moving the original on export.
- Manage connected folders and snapshots via the bundled CLI. Snapshots preserve metadata, not media backups.

RefShelf помогает собирать изображения, GIF и видео, оформлять их тегами и коллекциями и быстро находить нужное. Импорт делает копии, при обычном перетаскивании наружу RefShelf не перемещает оригинал. Для подключённых папок, резервных снимков и восстановления пока используется CLI. См. [Быстрый старт](QUICKSTART.md).

## Formats and limits · Форматы и ограничения

| Type | What to expect · Ограничения |
| --- | --- |
| JPEG/JPG/JFIF, PNG, WebP, GIF | The Windows image import path handles these families. Earlier Windows tests exercised sample files, not all variants or this unsigned draft on a clean system. Thumbnails can be unavailable for an individual file. GIF animates in the full preview. |
| MP4, WebM | Default import checks the container header, not whether the video or audio plays. Full verification requires a compatible standalone FFmpeg; it is not included in this candidate. Playback and thumbnail availability depend on the actual codecs and Windows/Electron support. |
| HEIC/HEIF | Import requires separately provided compatible `heif.dll` and `libde265.dll`; neither is bundled. The desktop full preview does not support HEIC/HEIF. Thumbnail and pixel-copy behavior can depend on Windows codecs and is not guaranteed. |
| Other types | AVIF, SVG, BMP and TIFF are outside this alpha scope. |

Поддержка отдельных кодеков зависит от файла и компонентов Windows. Быстрая проверка видео не проверяет воспроизведение. HEIC/HEIF не следует считать готовым из коробки. Системные перенос и вставка проверяются по отдельным приложениям; совместимость с PureRef, Figma и Miro не заявлена. Для важных данных сначала протестируйте отдельную библиотеку.

The target is **Windows x64**. A tested package on a development PC or with a fresh app profile is not proof of clean Windows compatibility. This portable candidate has no RefShelf Authenticode release signature; Windows may warn or block it. Do not bypass protections. Do not infer platform or codec support from the HTML prototype, a previous private package, or the mere file extension.

## Exact artifact · Данные кандидата

Fill these from the final verified candidate before G6:

- Exact source commit, Windows x64 ZIP filename and detached SHA-256. App/CLI candidate version: `0.1.0-alpha.1`.
- Windows build(s), architecture and environment: fresh profile or clean VM, and whether machine prerequisites were already present.
- Authenticode status; bundled runtime and any decoder prerequisites; package license and notice files.
- Format/interop exceptions from the exact archive verification, with untested paths marked distinctly.

[Build and publication gates](RELEASES.md) · [Safe usage and recovery](QUICKSTART.md) · [Security reports](../SECURITY.md).
