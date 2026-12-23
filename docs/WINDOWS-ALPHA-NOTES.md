# RefShelf 0.1.0-alpha.1 · Windows release notes

[English compatibility guide](en/formats.md) · [Форматы и совместимость на русском](ru/formats.md)

**Historical alpha.1:** [first public Windows x64 alpha](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.1). G6 approved the seventh candidate, source 8ca52e8. [Exact historical download and SHA-256](STATUS.md#previous-published-alpha1-historical). Earlier build records below are historical and must not be used to verify this download. Current [alpha.2 release notes](en/windows-alpha2.md) cover the newer build.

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

**Superseded private build — do not publish.** The owner identified UI problems in the initial manual acceptance (D-22). The following measurements apply to the original archive only; the fixed release candidate needs fresh verification.

## Exact artifact · Данные кандидата

The following identifies the exact **private**, unsigned release candidate, not an available public download. Later edits to this document do not change the source commit or archive.

| Artifact / evidence | Verified value |
| --- | --- |
| App / CLI · target | `0.1.0-alpha.1` · Windows x64 |
| Source commit | `9fad17128ce3d6363f1d506fe826e28b8fda6467` (clean) |
| Candidate ZIP | `RefShelf-0.1.0-alpha.1-windows-x64.zip` · 164,789,064 bytes (157.16 MiB) |
| ZIP SHA-256 | `1377a8274880e1183ac9f0dc9de00c0d0b24e2bc9e14835af0fe0322261ba371`; detached checksum: `RefShelf-0.1.0-alpha.1-windows-x64.zip.sha256` |
| Inner manifest SHA-256 | `6B2C6247CD009E97F039BDDB1F83FEF26DB6246B54E0208C2431E65D2D83B4EA`; 176 payload files rehashed |
| CLI SHA-256 / Authenticode | `D1EEB4292602E0B18B702BFD01F7B61D8D9D9035BF5A70A9A3C450ABE6BB8459` / NotSigned |
| GUI SHA-256 / Authenticode | `6C5E608D5AD6AABC47D95D1FF1769187F511C8D25A3C825EA8C06F47A2063391` / NotSigned |
| License inventory | 46 runtime components; retain the included license notices |

The ZIP was extracted into a path containing Unicode and spaces. On the Windows development host, a fresh application profile and an environment without development tools on PATH exercised the extracted app and CLI. Quick import succeeded for test PNG, JPEG, GIF and the licensed MDN MP4. PNG/JPEG thumbnails, original PNG viewing, MP4 metadata, catalog integrity and backup listing were checked. Without the additional decoders, full video validation and HEIC import returned `decoder_unavailable` and did not add media. This does **not** establish WebM/HEIC playback, behavior on a clean retail Windows VM, or what SmartScreen will show.

The original archive above was not accepted and must not be published.

## Second private candidate — superseded after manual review

| Artifact / evidence | Verified value |
| --- | --- |
| App / CLI / target | `0.1.0-alpha.1` · Windows x64 |
| Source commit | `1c1a9aba00a46c8592910a24bbd35a3a98f8d08f` (clean) |
| Candidate ZIP | `RefShelf-0.1.0-alpha.1-windows-x64.zip` · 164,792,161 bytes |
| ZIP SHA-256 | `2b8dcdba8ca295ce298cf63d5d51d9c65e04101f93581ec61a9490d67c3c9543` |
| Inner SHA256SUMS digest | `23F43A9F5F972F224ACE99CD05F116CCA997622C4ABAA20F05FF384E467C5FE2`; 177 payload files |
| CLI / GUI SHA-256 | `150E23CB5DEAE4DD0EFC904066C72E00A66085579E1FDA1079D7471F9EE2B2D4` / `86B546B4FEA6990A7376BD1E424F59567C3F5D80A8F993424A3CA6C4E14734D8` |
| Window icon SHA-256 | `D2226A695D4CDE7510AA355D035AE235FCED0F8096721835F0A0FDF2E3C83DC0` |
| Windows executable identity | ProductName, FileDescription, InternalName = RefShelf; OriginalFilename = RefShelf.exe; ProductVersion = 0.1.0-alpha.1; unsigned |

The exact extracted package passed CLI checks and three real Windows desktop regression flows in a disposable profile/library. Favorite on/off preserved the selected card, scroll offset and decoded grid/inspector images; Cancel left tag and saved collections unchanged, explicit dependency confirmation removed only the tag and matching predicates in one revision, all 110 source files and 110 owned copies retained their hashes; jumping from a report with one duplicate and one failure to a card and back preserved the report and retry action. The extracted PE identity and icon were verified; actual Task Manager/taskbar appearance, clean retail Windows and download-time SmartScreen remain unverified. The archive was privately provided to the owner; additional feedback (D-25–D-29) supersedes it. Do not publish this archive. No G6 approval or public release/tag yet.


## Third private candidate — superseded after manual review

| Artifact / evidence | Verified value |
| --- | --- |
| App / CLI / target | `0.1.0-alpha.1` · Windows x64 |
| Source commit | `b04b9a61a3bfd025314bd471e8afb6db59d4b71d` (clean) |
| Candidate ZIP | `RefShelf-0.1.0-alpha.1-windows-x64.zip` · 164,792,880 bytes |
| ZIP SHA-256 | `3cef9e4c4e117ea7f7769a89af12f687e8bdd70a32732fce64fe27d55b78c696` |
| Inner SHA256SUMS digest | `3C50A42248C25A01F3D992FEC2EDB541FDCFBE70E9BCA404799BFC822D707538`; 179 payload files |
| CLI / GUI SHA-256 | `102101A6B2571DB8B2F598665A91A2160293529A9517833BD0E2D93E2DB3E711` / `86B546B4FEA6990A7376BD1E424F59567C3F5D80A8F993424A3CA6C4E14734D8` |
| Preload SHA-256 | `E4387C3CF02A63C28C446AD1D868CE7503E69B4B6B7909C55DAA9FC082139FF2` |

The exact extracted package passed CLI/manifest and PE identity checks. In a disposable Windows profile/library, verified favorite/selection/thumbnail stability, inline note save, dependent tag cancellation/consent with 110 source and owned hashes, return to a partial import report, clean import auto-close/count, and return from the library chooser preserving the saved note. Separate synthetic UI and desktop tests verified the original-file action permissions and launch parameters; actual third-party viewer/editor launches were not exercised. Real hidden Electron restart testing on isolated fixtures confirmed automatic restore of the last matching library and safe chooser behavior. Build is unsigned; clean consumer Windows and download-time SmartScreen remain unverified. [Desktop CI](https://github.com/00NIN00/refshelf/actions/runs/51068131096) and [Windows packaging CI](https://github.com/00NIN00/refshelf/actions/runs/51068130918) passed at the exact source SHA. The archive was privately provided to the owner; D-30 feedback supersedes it. Do not publish this archive. G6 publication remains unapproved.

## Fourth private candidate — superseded after manual review

| Artifact / evidence | Verified value |
| --- | --- |
| App / CLI / target | `0.1.0-alpha.1` · Windows x64 |
| Source commit | `39e22db8c1e38d21b22a66ac55c226c1e2c3731d` (clean) |
| Candidate ZIP | `RefShelf-0.1.0-alpha.1-windows-x64.zip` · 164,802,322 bytes |
| ZIP SHA-256 | `ea54b5e3147ca1f79eae1e2eedff240d9bede0b96676b9328c21c62287e071a1` |
| Inner SHA256SUMS digest | `EB71B5FB675E83DEB47B166CEC26A3ABEE00F2144A88DA4A76EC55B8C7827492`; 179 payload files |
| CLI / GUI SHA-256 | `B89F26F1AE1F3C637BD5836605B1AEFD8B540352228CB80458FEE705AEB830E1` / `86B546B4FEA6990A7376BD1E424F59567C3F5D80A8F993424A3CA6C4E14734D8` |
| Preload SHA-256 | `8942B92523564A13D2326E32C92EDBC12FCECD08ECE0125FF4405E5179B75212` |

The exact extracted package passed CLI help/version/capabilities/init/check, manifest and PE identity/icon checks. In a separate test profile, the real Rust process, preload and renderer emitted 138 genuine events for 12 attempted imports; the final report independently confirmed 10 added, 1 duplicate and 1 QuickTime-only file rejected. File counts and per-phase byte bars advanced from measured values; no guessed overall percentage. Live tag filtering passed four-case signed truth-table checks, left/right repeat toggles, keyboard selection, Ctrl+Alt+O in both search inputs and Escape focus return. Rust workspace, rustfmt, Clippy, TypeScript, 29 Node tests and 19 browser regression scenarios passed. [Desktop CI](https://github.com/00NIN00/refshelf/actions/runs/51073420023) and [Windows packaging CI](https://github.com/00NIN00/refshelf/actions/runs/51073420071) passed for the exact source SHA. The third candidate CLI was also exercised by 64 standalone calls and two persistent sessions against isolated newly created and older libraries; the new package includes the progress-capable CLI. Shared clipboard and actual Recycle Bin were not exercised in this agent CLI session. The source includes the portable [RefShelf skill](../skills/refshelf/SKILL.md) and [CLI guide](CLI-AGENT-GUIDE.md). The archive was privately provided to the owner; clean retail Windows, SmartScreen, and public release remain unverified/unapproved. No G6 approval.
## Fifth private candidate — superseded before delivery

Source `9aab5755e07204ce1425ad71bb2a8ae35769189e`, clean; ZIP 164,802,711 bytes, SHA-256 `b99724da6d154147ce5e88bc876b3e6686ab74ed1062f828297cf3f7ef1f97f3`, inner manifest `629FE2EB6F251E1167389B0229284E558F4664FC96FA53795089530319E2533C` (179 payload files). In extracted real Electron and Rust, 138 progress events, 12 attempts, long filename clipped, measured viewport/dialog/panel/bars jitter 0 px throughout observed phases; preview inside clicks and drag remained open, backdrop closed. TypeScript, geometry cases (1 and 512 files), preview, search and report regressions passed. [Desktop CI](https://github.com/00NIN00/refshelf/actions/runs/51075999418) and [packaging CI](https://github.com/00NIN00/refshelf/actions/runs/51075999428) passed. Additional owner feedback D-34–D-36 supersedes this archive; no publication or G6 approval.
## Sixth private candidate — superseded after manual review

| Artifact / evidence | Verified value |
| --- | --- |
| App / CLI / target | `0.1.0-alpha.1` · Windows x64 |
| Source commit | `5364bfe4811d832cac7d7871e6b4f34e59281544` (clean) |
| Candidate ZIP | `RefShelf-0.1.0-alpha.1-windows-x64.zip` · 164,803,144 bytes |
| ZIP SHA-256 | `0cf627485685f0fff6e9a9bc708ac0fbabf87579c3531b5ef8949ebf9af213ea` |
| Inner SHA256SUMS digest | `5CDD6BB1A1657A716FEBC2664027A40D37623F544BA30EDB504712E1C9A13F6D`; 179 payload files |
| CLI / GUI SHA-256 | `B89F26F1AE1F3C637BD5836605B1AEFD8B540352228CB80458FEE705AEB830E1` / `86B546B4FEA6990A7376BD1E424F59567C3F5D80A8F993424A3CA6C4E14734D8` |
| Preload SHA-256 | `8942B92523564A13D2326E32C92EDBC12FCECD08ECE0125FF4405E5179B75212` |

Exact extracted package: manifest, CLI help/version/capabilities/init/check and PE identity verified; unsigned. Separate test profile confirmed search reset/clear and outside dismissal, mixed plus affects only selected cards and preserves unrelated memberships, ordinary smart-save backdrop and actual explicit save, persistent partial import report and preview dismissal. The fifth geometry fix is unchanged. Local TypeScript and focused UI checks passed. [Packaging CI](https://github.com/00NIN00/refshelf/actions/runs/51077554564) passed; [initial Desktop CI](https://github.com/00NIN00/refshelf/actions/runs/51077548697) failed one immediate focus/blur assertion; all other observed cases passed. A test-only change now waits for the UI to settle before asserting hidden and aria-expanded, with explicit step labels; unchanged bundle reproduced deferred removal in eight throttled trials and eventually closed in all. This is not a new binary or approval. [Repeat Desktop CI](https://github.com/00NIN00/refshelf/actions/runs/51078569392) and [packaging CI](https://github.com/00NIN00/refshelf/actions/runs/51078569427) passed at test-only commit `91b456e`. D-37 supersedes this archive. G6 still pending.
## Seventh private candidate — awaiting G6

| Artifact / evidence | Verified value |
| --- | --- |
| App / CLI / target | `0.1.0-alpha.1` · Windows x64 |
| Source commit | `8ca52e8f2ee3d731dac0ef0223b669bc1bfeec40` (clean) |
| Candidate ZIP | `RefShelf-0.1.0-alpha.1-windows-x64.zip` · 164,825,655 bytes |
| ZIP SHA-256 | `819a9197fefa1268fbe1db67fb1a7f0e3c3a53858560df1490cbb4c452759fa5` |
| Inner SHA256SUMS digest | `E2AA5426A000DF3E92F63775E3AD5137D3A64EC9564B3B0244F303B8E3BCF0A8`; 179 payload files |
| CLI / GUI SHA-256 | `484B2C3CECCD577B72E111384AC555F4B3C304081CB2FE167E9DF5C4D79C0899` / `86B546B4FEA6990A7376BD1E424F59567C3F5D80A8F993424A3CA6C4E14734D8` |
| Preload SHA-256 | `8942B92523564A13D2326E32C92EDBC12FCECD08ECE0125FF4405E5179B75212` |

The exact extracted CLI and GUI passed hidden smoke on isolated synthetic media. The selection aggregate reported two selected cards, one favorite and mixed notes. Guarded CLI batch edited once; stale revision refused all writes. GUI toggled both selected favorites from mixed to all to none; consent alone did not write notes; explicit Save after consent applied both notes in one revision, third card and source/owned hashes unchanged. Rust fmt/Clippy/workspace (11 serve tests), TypeScript, 29 Node tests and four new focused bulk scenarios plus existing favorite/assignment/inspector passed. [Desktop CI](https://github.com/00NIN00/refshelf/actions/runs/51080300448) and [Windows packaging CI](https://github.com/00NIN00/refshelf/actions/runs/51080300475) passed for the exact source SHA. New CLI commands are documented with feature detection in the portable [Skill](../skills/refshelf/SKILL.md) and [guide](CLI-AGENT-GUIDE.md). The unsigned ZIP was tested by the owner and explicitly approved for public release on 22 December 2026 (G6, D-38). This exact ZIP is now published; the downloaded checksum was verified. No clean retail Windows or SmartScreen claim.
[Build and publication gates](RELEASES.md) · [Safe usage and recovery](QUICKSTART.md) · [Security reports](../SECURITY.md).
