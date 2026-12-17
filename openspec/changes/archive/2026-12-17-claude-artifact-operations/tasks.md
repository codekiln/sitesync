# Tasks

## 1. Operation table in the core

- [x] 1.1 Add the Claude operation table to `crates/sitesync-sdk/src/agent.rs`, use it in `agent_for`, check each Claude operation call's arguments in `check_calls`, and print each call's two tools in `order show`; verify with tests named for a read operation that carries a write action and an unknown argument key.

## 2. Built-in result parsers

- [x] 2.1 Record the built-in tools' results from the live test artifact outside the repository and turn them into fixtures with `mise run fixtures:redact`; verify `mise run live-ids:scan` passes.
- [x] 2.2 Parse `Artifact` `list`, the files listing, `read`, `read` with `paths`, and `ArtifactData` `list` in `crates/sitesync-claude`; verify with the fixtures and with tests named for a forged header, a second declaration tag, a truncated SHA-256 that does not match, a path with `..`, a file the order did not name, and an injected list line.

## 3. Adapter flow

- [x] 3.1 Make every call an operation with `connector` and `builtin` arguments, detect the tool set from the first round, and add `SITESYNC_CLAUDE_URL`; verify the unit tests and `crates/sitesync-claude/tests/e2e.rs` pass with the connector set.
- [x] 3.2 Add the built-in flows for status, publish (one write and a confirming read) and pull; verify with end-to-end tests that act as a built-in agent, including a refused publish and a removed file.
- [x] 3.3 Update `crates/sitesync-live` (the adapters file it writes and its stand-in host for the Claude adapter); verify its tests pass.

## 4. Documentation and skill

- [x] 4.1 Put the operation table in `docs/adapters.md` and in the `sitesync-agent-step` skill source, update the Claude adapter section, run `rulesync generate`; verify `mise run docs:lint` and `mise run rulesync:check`.

## 5. Integration

- [x] 5.1 Run `mise run ci` and verify it passes.
