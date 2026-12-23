# RefShelf skill for agents

**English** · [Русский](../ru/agent-skill.md) · [Documentation](index.md)

The portable skill is the [`skills/refshelf` folder](../../skills/refshelf/), with a single [`SKILL.md` implementation](../../skills/refshelf/SKILL.md) shared across languages. It teaches an agent to use the local CLI. It is not a binary, plug-in service, permission grant or separate installer.

## Install and try it safely

1. Copy the entire `refshelf` skill folder into a skill directory supported by your agent client. Refresh its skill list or start a new session according to that client's instructions.
2. Separately extract the [official Windows portable ZIP](https://github.com/00NIN00/refshelf/releases/tag/v0.1.0-alpha.2). The CLI is `resources\refshelf.exe` inside the extracted ZIP. See [Getting started](getting-started.md) for the application package and [CLI guide](cli.md) for commands.
3. Give the agent the trusted CLI path and the exact path to a disposable library. Start read-only, for example: “Use the RefShelf skill with this CLI and this library. Check the library and list its tags. Do not change files or catalog entries.”

The skill is portable between clients that support Agent Skills. How Codex, OpenGhost, OpenCode or another client discovers skills, and whether it has permission to run commands on the Windows machine, depends on that client and its configuration. Discovery has not been verified in every client. Without skill discovery you can still use the CLI directly. Nothing here opens a library, grants terminal access or bypasses approvals.

## Use a persistent session when needed

For repeated requests, `serve <approved-absolute-library-path>` accepts one UTF-8 JSON request per line on stdin, without `--json`. Start with:

```json
{"id":"hello","method":"protocol.info","params":{}}
```

Correlate replies by `id`; lines with `event` are events, not final results, even if an event carries the request ID. Close stdin when finished. `catalog.search` is the protocol equivalent of the CLI `search`; method names and arguments are not interchangeable. Use one-shot commands unless you need a session and know the installed protocol.

Before a state-dependent bulk edit, call `item.metadata` with `ids`. Use the same IDs and its actual `catalog_revision` as `expected_revision` in `item.edit_many`, with exactly one of `note` or `favorite`. Mixed notes are not empty and replacing them needs confirmation. On `stale_page`, reread rather than replaying. The input frame limit is 1 MiB; don't turn an oversized atomic request into an invisible series of writes.

## Keep the agent in scope

Only use the identified library and approved folders. Keep real media, catalog files, local paths and diagnostic output private. Don't assume missing media should be cleaned up or substitute the Recycle Bin for removing a collection link. Don't replay an interrupted mutation without first checking persisted state. See [Security](security.md).
