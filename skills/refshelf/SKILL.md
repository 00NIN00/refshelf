---
name: refshelf
description: Use when working with a RefShelf media library through its Windows CLI to import files, search and tag cards, manage collections or sources, or inspect and restore catalog snapshots.
---

# RefShelf CLI

Operate on the library the user identified. Do not initialize a folder merely because opening it failed. Use the existing RefShelf package; this skill is instructions, not a binary, service, or permission to edit files.

## Find and verify the CLI

In an approved extracted portable package use **`resources/refshelf.exe`**, not the GUI `RefShelf.exe` at its root. If no package was named, look in the relevant project/package directory or use a known, trusted CLI path; do not recursively scan the user's disk, download a replacement or assume a PATH entry is correct. If several libraries match, ask which to use. PowerShell from the package root:

```powershell
$cli = (Resolve-Path '.\resources\refshelf.exe').Path
& $cli --help
& $cli --version --json
& $cli capabilities --json
& $cli library info $lib --json  # $lib = confirmed library path
```

Pass arguments as separate values (including paths with spaces); do not interpolate names into shell commands. For CLI JSON output, `--json` is the **last** argument. Reopen by passing the same library path on the next call. Use `library init <new-empty-directory>` only to create a requested new library. If syntax differs by version, read the installed CLI's help; do not guess commands, flags, IDs or catalog tables.

## Search and act on the right cards

1. Resolve names with `tag list <lib> --json` and `collection list <lib> --json`; use returned IDs. Distinguish an “archived” **tag** from actual archived card state: actual archived cards are already excluded from searches. Search results can include missing/unavailable cards. Before a broad mutation, clarify ambiguous requests such as "not archived" if the tag versus state distinction changes the target set.
2. Write UTF-8 JSON files into your own temporary workspace. Run `search <lib> <query.json> [page.json] --json` (paths to files, not inline JSON). `{}` means all searchable cards. Example for **tagged school OR not tagged archived**, replacing placeholders with actual IDs:

   ```json
   {"version":1,"include":["SCHOOL_TAG_ID"],"exclude":["ARCHIVED_TAG_ID"],"match":"OR","tag_logic":"signed"}
   ```

   With `"match":"AND"`, both conditions must hold. Without `"tag_logic":"signed"` exclusions are global, even with OR. Do not silently substitute one rule for the other. Other query fields: `text`, `favorite`, `untagged`, `collection` (manual collection ID), and `types` (list drawn from `image`, `gif`, `video`).
3. Start with e.g. `{"limit":50}`. Collect `items[].id`; write the **entire** returned `next_page` object unchanged to the page file until null. Deduplicate IDs and check count against `total`. Keep the same query/library; on `stale_page`, discard accumulated IDs and restart. Search first, mutate only after all pages are collected.
4. To apply a requested tag, create it only if missing and within scope, preferably **before** collecting pages. Write this minimal patch, using its real ID:

   ```json
   {"add_tags":["REVIEW_TAG_ID"]}
   ```

   Call `item assign <lib> <patch.json> <card-id>... --json`. For manual collections use `add_collections`; remove links only via explicit `remove_tags`/`remove_collections`. `changed_links` may be less than the number of cards (already assigned). Before a large mutation recheck `library info` against the search's `catalog_revision`. Rerun the query if stale: assignment takes IDs, not an atomic “assign where query still matches” predicate. If the selection exceeds the command-line limit, don't report bulk success or silently switch to non-atomic batches. Smart collections store **queries**, not manually assigned IDs: `smart create <lib> <name> <query.json>`.

## Import, edit, recover

- `import <lib> [--tag <id>] [--collection <id>] <files...> --json` copies originals into the library. It is not `item import`. Parse stdout even on exit **10**: inspect `added`, `promoted`, `duplicate`, `failed`. A duplicate returns its existing ID; don't assume tag/collection options were merged. Explicitly assign that ID if requested. Retry only failed inputs by original index/path, with the same intended options after fixing the reported cause. If the process died without a final report, inspect current catalog state first.
- Other command failures typically emit JSON on **stderr**: inspect `error.code`, exit status and message. Do not parse localized display text. A rejected or unavailable decoder does not authorize altering the original.
- `item info <lib> <id>`, `item edit <lib> <id> note <text>`, and `item edit <lib> <id> favorite true` use card IDs; edits persist. Notes, favorite flags and tag links edit catalog metadata; `item rename` takes a **stem** and can change a real filename. `item trash` can move a real external original into the Windows Recycle Bin. Don't substitute trash for “remove from collection.” Confirm the intended file/remove scope if unclear; avoid shared clipboard or opening external apps unless requested.
- `source list`, `source add` and `update <lib> --source <source-id>` manage indexing. Missing is not permission to clean up. `library check` checks integrity. `backup create <lib>` saves a catalog snapshot and `backup list <lib>` enumerates snapshots. `backup restore <lib> <snapshot-name> <new-nonexistent-destination>` restores metadata and available matching originals into a separate library, not missing bytes. Check the restored library, not just the exit code. Keep the source intact. `library recover` is different: use for a hot SQLite journal, not routine snapshot restore.

If the installed help lists it, use `item edit-many <library> favorite <true|false> [--expected-revision <revision>] <IDs...> [--json]` or `item edit-many <library> note <text> [--expected-revision <revision>] <IDs...> [--json]` to set one value atomically across the explicit selection. The result `{"affected":2}` counts unique cards actually changed; zero does not advance the revision. Recheck selection and notes before replacing or clearing different existing values; get explicit confirmation for that replacement. On conflict, reread rather than retrying stale values. Do not silently chunk or emulate atomic edits with a loop on an older CLI.

Do not rely on the alpha version number for bulk support. Use global `--help` as authoritative: look for `item metadata` and `item edit-many` with `--expected-revision`. Standalone `item metadata <library> <IDs...> [--json]` returns the same aggregate described below. Take its actual revision into `item edit-many` via `--expected-revision <revision>` immediately after the value and before the IDs. For a state-dependent atomic edit, use the guarded RPC: send `{"id":"s","method":"item.metadata","params":{"ids":["CARD_A","CARD_B"]}}` (real IDs). Its result has `total`, `favorite_count`, `catalog_revision`, and `note` equal to `{"kind":"common","value":"..."}` or `{"kind":"mixed"}` (not an empty note). After any required confirmation, send e.g. `{"id":"e","method":"item.edit_many","params":{"ids":["CARD_A","CARD_B"],"favorite":true,"expected_revision":42}}` using the **same IDs and actual read revision**. Exactly one of `favorite` or `note` is allowed. The optional RPC guard rejects stale plans with `stale_page`; reread, then reconsider intent/confirmation. The standalone flag gives the same stale-revision protection. Bulk RPCs are subject to the 1 MiB input frame limit, not a separate ID-count cap. If unsupported or oversized, explain the limit; do not silently split an atomic request.

For sustained work, `serve <approved-absolute-library-path>` accepts UTF-8 NDJSON on stdin without `--json`: `{"id":"1","method":"protocol.info","params":{}}`. Correlate replies by ID; distinguish unsolicited event lines. Method names/parameters differ from standalone commands (e.g. `catalog.search` vs `search`). Use the validated one-shot workflow unless the installed protocol is known.
