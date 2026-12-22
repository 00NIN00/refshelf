# RefShelf CLI

**English** · [Русский](../ru/cli.md) · [Documentation](index.md)

## Find the CLI and check the library

Extract the entire Windows portable ZIP. From its root, use `resources\refshelf.exe`, not the windowed `RefShelf.exe`. No login or open app window is needed. Use a known, trusted package and a library you chose; do not guess a PATH entry or scan the disk. See [Getting started](getting-started.md) and [File formats](formats.md).

```powershell
$cli = (Resolve-Path '.\resources\refshelf.exe').Path
$lib = 'C:\Test\RefShelfDemo'
& $cli --help
& $cli --version --json
& $cli capabilities --json
# Only for a new library: parent must exist; destination must be new or empty.
& $cli library init $lib --json
& $cli library info $lib --json
& $cli library check $lib --json
```

For an existing library, skip `init`. If opening or checking fails, inspect the error instead of initializing again. Pass the approved library path on every call; for automation, check its library ID with `library info` before writes. Pass arguments separately rather than composing shell commands from names or paths.

## Import files and handle partial success

```powershell
& $cli import $lib 'C:\Test\photo.jpg' 'C:\Test\clip.mp4' --json
$status = $LASTEXITCODE
```

Import copies the originals into the library and leaves the input files in place. Optional `--tag <id>` and `--collection <id>` use existing IDs. Place `--json` last; read stdout, stderr and the exit code separately. Even on exit **10** (partial result), parse stdout for `added`, `promoted`, `duplicate` and `failed`. A duplicate returns the existing ID; don't assume it inherits the requested tags or collections. Assign those explicitly if needed. Fix and retry only failed inputs; if the process died without a final report, inspect library state first. Command-level failures report a structured `error.code` on stderr in JSON mode; don't automate from localized messages.

## Search, tag and organize

Get real IDs from `tag list <library> --json` and `collection list <library> --json`; use `tag create <library> <name>` or `collection create <library> <name>` if needed. `search <library> <query.json> [page.json] --json` takes paths to UTF-8 JSON files, not inline JSON. `{}` selects all searchable cards. Archived cards are already excluded; an “archived” tag is separate, and missing active files may still appear.

```json
{"tag_logic":"signed","match":"AND","include":["ID_A"],"exclude":["ID_B"]}
```

This means **A and not B**. Change `match` to `OR` for **A or not B**. Without signed logic, exclusions apply globally, even with OR. For paging, start with `{"limit":50}` in a separate file and pass back the entire `next_page` object unchanged until it is null. Keep the same query; on `stale_page`, discard collected IDs and restart. For broad updates, finish reading all pages, deduplicate IDs, check the selection and recheck the catalog revision before assigning.

```text
item assign <library> <patch.json> <card-id>... --json
smart create <library> <name> <query.json> --json
```

An assignment patch such as `{"add_tags":["ID_A"],"add_collections":["ID_C"]}` applies to the explicit card IDs. Remove links with `remove_tags` or `remove_collections`. `changed_links` counts changed links, not cards. A manual collection holds links; a smart collection stores a query and is not an assignment target. Assignment is not an atomic “update everything that still matches” operation.

## Edit notes and favorites

Use `item info <library> <id>` and `item edit <library> <id> note <text>` or `item edit <library> <id> favorite true` for one card. For a batch, first check global `--help` for both commands and the revision flag; alpha version numbers alone don't distinguish support.

```text
item metadata <library> <card-id>... --json
item edit-many <library> favorite true --expected-revision <revision> <card-id>... --json
item edit-many <library> note <text> --expected-revision <revision> <card-id>... --json
```

The summary returns `total`, `favorite_count`, `catalog_revision` and `note` (`common` with its value, or `mixed`, which is not an empty note). Use the same card IDs and the returned revision. An empty note clears it. Confirm before overwriting or clearing different existing notes. Update exactly one field per transaction. `affected` counts cards actually changed; zero does not advance the revision. On `stale_page`, reread and review before deciding again. If batch support is missing or the request is too large, don't quietly split it into smaller writes.

## Index folders and protect originals

```text
source list <library> --json
source add <library> <approved-folder> --json
update <library> --source <source-id> --json
```

Adding a source registers the folder; `update` scans it separately and indexes files in place, rather than copying them. Inspect failures and warnings before acting on missing files. The published 0.1.0-alpha.1 ZIP uses the CLI for connected folders. For a build that includes the desktop interface for folders, see [Getting started](getting-started.md#connect-an-existing-folder). Don't run `source cleanup` just because a drive is unplugged or files aren't reachable. `item rename` takes a filename without its extension and can rename a real file. `item trash` can move a real external original into the Windows Recycle Bin; it is not “remove from collection.” Confirm the intended originals before destructive operations. The clipboard is shared system state. See [Security](security.md).

## Back up or recover

- `backup create <library> --json` saves a catalog snapshot; `backup list <library> --json` shows available snapshots.
- `backup restore <library> <snapshot-name> <new-destination> --json` restores into a separate, nonexistent destination. It restores metadata and available matching originals, not missing bytes. Keep independent media backups and check the restored library with `library check`.
- For `recovery_required`, close all clients, leave `catalog.sqlite` and `catalog.sqlite-journal` together, and run `library recover <source> <new-destination> --json` to recover into a new folder outside the source. It is not snapshot restore; a healthy library returns `no_recovery_needed`. Don't edit or delete the journal.

See [Agent skill](agent-skill.md) for installing the skill and using the optional long-running protocol.
