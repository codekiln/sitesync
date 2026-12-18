# Proposal

## Why

A work order does not record which adapters file the command that wrote it used, so `sitesync resume ORDER` reads the default adapters file ([#151](https://github.com/codekiln/sitesync/issues/151)). When the person ran `plan`, `apply` or `pull` with `--adapters FILE`, or the agent's shell has another `XDG_CONFIG_HOME`, `resume` stops with "no adapter for copy", or runs a program from a different file with that file's tool lists. The agent-step dry run in Claude Code and Codex hit the first case.

## What Changes

- **BREAKING** A work order records the absolute path of the adapters file its command loaded, inside the part its hash covers. The order format's version goes from 2 to 3, and `resume` refuses a version 2 order with the existing message to run the command again.
- `resume`, in `sitesync` and in `sitesync-live`, checks the adapters file it was given against the order's and refuses a different one before it starts any adapter. The recorded path is a check only: `resume` never loads a file because the order names it.
- The last line `sitesync` prints when it stops for an agent names the adapters file as well as the order: `{"order":"…","adapters":"…"}`.
- The `sitesync-agent-step` skill continues an order with `sitesync resume ORDER --adapters FILE`, taking `FILE` from that line, and stops without guessing when it has no such line and `resume` refuses.
- `sitesync order show` prints the order's `adapters`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `adapter-protocol`: the agent step's work order names its adapters file, `resume` refuses another file, and the exit-4 line names the file.

## Impact

- `crates/sitesync-sdk/src/agent.rs`: the order's `adapters` field, version 3, the check in resume.
- `crates/sitesync/src/main.rs`: the exit-4 line, `resume` help.
- `crates/sitesync-live`: orders it writes for the harness record no file; `live:test` and `demo:deploy` resume through the SDK check.
- `.rulesync/skills/sitesync-agent-step/SKILL.md` and its generated copies, `docs/adapters.md`, `docs/security.md`.
- Orders written by an older sitesync must be written again.
