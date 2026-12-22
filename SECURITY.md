# Security · Безопасность

RefShelf's Windows desktop alpha is being prepared. The HTML prototype is not a desktop release. Use an isolated test library, keep a separate copy of important media, and follow the notes for the exact build you test.

## Report privately · Как сообщить приватно

Use **Report a vulnerability** on the repository’s [Security page](https://github.com/00NIN00/refshelf/security) if private reporting is enabled. If unavailable, open a public issue asking for a private channel, **without** disclosing the vulnerability or any personal data.

Если приватный отчёт на GitHub недоступен, создайте issue только с просьбой о приватном канале. Не описывайте уязвимость публично. Достаточно версии/коммита, кратких шагов на синтетических файлах и ожидаемого и фактического результата. Не отправляйте токены, личные медиа, базы или полные пути.

## Data handling · Как обрабатываются данные

Import copies source files. Thumbnails do not replace originals. Sending a file to the Windows Recycle Bin is a distinct, confirmed action and can affect a connected external original; there is no silent permanent-delete fallback. Catalog snapshots are not backups of media files. For precautions and recovery, see [Quick start](docs/QUICKSTART.md).
