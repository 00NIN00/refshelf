# RefShelf в GitHub

Публичный репозиторий: [00NIN00/refshelf](https://github.com/00NIN00/refshelf). Код и документация — MIT; демомедиа сохраняют [собственные лицензии](../THIRD_PARTY_NOTICES.md). Настройки ниже проверены через GitHub API 30 ноября 2026 года.

## Ветки и проверки

- `main` защищён, включая владельца: PR, актуальность относительно main и обязательный контекст `prototype-checks`.
- Force push и удаление main запрещены; линейная история и разрешение обсуждений обязательны. Разрешён squash merge; автоматическое слияние выключено.
- Обязательных GitHub approvals — 0: владелец и агент используют один аккаунт, который не может одобрить собственный PR. Это не отменяет ручные G0–G6 из [плана](superpowers/plans/2026-11-30-refshelf.md).
- Actions разрешает только `actions/checkout`, `actions/setup-node`, `actions/upload-artifact`; workflows закрепляют их точными SHA. Токен workflow по умолчанию read-only; автоматическое одобрение PR запрещено.
- Workflows опубликованы в [PR #14](https://github.com/00NIN00/refshelf/pull/14). Первый реальный [запуск prototype-checks](https://github.com/00NIN00/refshelf/actions/runs/46502859618) успешен; готовность PR определяется проверками последнего коммита. До G0 PR остаётся открытым, слияние и P01 ждут владельца.
- **Prototype checks** собирает HTML и запускает браузерные сценарии на Windows. **Prototype bundle (not desktop)** собирает пакет для PR; после слияния доступен также ручной запуск. В артефактах bundle находится `refshelf-prototype` с HTML, лицензиями и SHA-256; это не установщик приложения.

## Авторизация сопровождения

Подключённый GitHub-плагин при записи возвращал 403. Для CLI/Git владелец создал fine-grained token, выбрав только `00NIN00/refshelf`: Contents, Workflows, Actions, Pull requests и Issues с записью; Metadata — обязательное чтение. Поля аккаунта не запрашивались. Прежняя попытка расширить OAuth Git Credential Manager отменена.

В этой рабочей копии Git использует отдельный namespace `refshelf`, полный путь репозитория и режим PAT. Токен хранится в Windows Credential Manager; глобальные credentials других проектов не менялись. Для API брать его через Git credential helper с `path=00NIN00/refshelf.git`, из cwd проекта, без вывода значения и без fallback к глобальному credential. При истечении срока владелец обновляет выбранный токен в настройках GitHub. Эти локальные настройки не входят в клон — новый компьютер авторизуется отдельно.

Включены secret scanning и push protection, Dependabot alerts/security updates, приватные сообщения об уязвимостях. Dependabot предлагает обновления PR; автоматически принимать их нельзя. Публикация настоящего приложения остаётся отдельным G6; сейчас нет desktop-релиза.

## Задачи

| Этап | Задача | Ручная граница |
| --- | --- | --- |
| P00 — публичная основа | [#2](https://github.com/00NIN00/refshelf/issues/2) | G0 перед началом P01 |
| P01 — системные возможности Windows | [#3](https://github.com/00NIN00/refshelf/issues/3) | G1 |
| P02 — Rust-ядро, формат и CLI | [#4](https://github.com/00NIN00/refshelf/issues/4) | G2 после P04 |
| P03 — импорт, идентичность, rename | [#5](https://github.com/00NIN00/refshelf/issues/5) | G2 после P04 |
| P04 — каталог и поиск | [#6](https://github.com/00NIN00/refshelf/issues/6) | G2 |
| P05 — папки, удаление, возврат | [#7](https://github.com/00NIN00/refshelf/issues/7) | G3 |
| P06 — GUI существующего прототипа | [#8](https://github.com/00NIN00/refshelf/issues/8) | G4 после P07 |
| P07 — реальные входы и передача | [#9](https://github.com/00NIN00/refshelf/issues/9) | G4 |
| P08 — надёжность | [#10](https://github.com/00NIN00/refshelf/issues/10) | G5 после P09 |
| P09 — производительность и UX | [#11](https://github.com/00NIN00/refshelf/issues/11) | G5 |
| P10 — Windows alpha | [#12](https://github.com/00NIN00/refshelf/issues/12) | G6 перед публикацией |
| P11 — Linux/Wayland/Niri | [#13](https://github.com/00NIN00/refshelf/issues/13) | Отдельная приёмка после Windows |

Три milestones: Foundation and native feasibility, Windows alpha, Linux and Wayland. Метки разделяют тип работы, область, ручную проверку и блокировку. Issues содержат задачи/модели/файлы из плана; закрытие issue не разрешает пропустить gate.

## Что проверено локально

На чистом публичном клоне commit `6eb59cd`: `npm ci --ignore-scripts`, `npm run verify`, `npm run bundle:prototype` — успешно. Пройдены 17 основных, 8 дополнительных, 6 сценариев коллекций, 5 вариантов сетки и отдельная проверка клавиатуры импорта, без ошибок страницы. Проверены 18 атрибуций, синтаксис скрипта и локальные ссылки. Это проверка HTML-прототипа на этой Windows, не доказательство native-интеграций, Rust-среды или выполнения GitHub Actions.
