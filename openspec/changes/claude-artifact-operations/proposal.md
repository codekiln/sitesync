# Proposal

## Why

The Claude adapter's work orders name the tools of the `claude-artifacts` MCP server that Claude Code 2.1.345 provided. Claude Code 2.1.346 replaced that server with two built-in tools, `Artifact` and `ArtifactData`, which return text instead of JSON. In such a session an agent cannot carry out a Claude work order, so `plan`, `apply` and `pull` stop at the first Claude status read (issue #73).

## What Changes

- A Claude work order names an operation, such as `read_artifact` or `publish_artifact`, instead of a tool. Each call carries the arguments for each tool set the adapter can address: `connector` for the `claude-artifacts` server and `builtin` for `Artifact` and `ArtifactData`. The agent makes the call with the tool set its session has.
- One table, in `docs/adapters.md` and in the `sitesync-agent-step` skill, maps each operation to its connector tool and to its built-in tool and action. `sitesync order show` prints, for each such call, the two tools it maps to.
- The core checks each Claude operation's arguments: only `connector` and `builtin`, and a `builtin` action that is the operation's own, so a read operation can never carry a write action. The `tools` allowlist names operations. **BREAKING**: an adapters file that lists the old tool names for `sitesync-claude` must list the operation names.
- The adapter reads the built-in tools' text results strictly and refuses any that do not match: a header that names another artifact, version or owner, a second declaration tag, a file listed twice or not named by the order, a path with `..`, or a truncated SHA-256 that is not the start of the file's full SHA-256.
- With the built-in tools, `status` computes the build digest from the full SHA-256 that `Artifact` `read` with `paths` reports for every file the artifact lists. The 32-digit hash that the files listing shows is used only as a cross-check.
- With the built-in tools, a publish is one `Artifact` `publish` with the artifact's `url`, the page and the other files by path, files the build no longer holds set to `null`, and the capability declaration. The adapter then reads the artifact again and answers `ok` only when it shows the build's digest and the declaration it asked for.
- `SITESYNC_CLAUDE_URL` pins the artifact's address, which the built-in tools need, for a copy that has no record yet.
- The old tool set keeps working. Its calls take one more round for `status`, `publish` and `pull` than before, because the adapter learns which tool set answered from the first round's results.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `claude-adapter`: work orders name operations with arguments for both tool sets; the adapter reads results from either set; status computes the digest from full SHA-256 values; a built-in publish is confirmed by a second read; `SITESYNC_CLAUDE_URL`.
- `adapter-protocol`: the core checks the arguments of a Claude operation, and `order show` names the tools each Claude operation maps to.

## Impact

`crates/sitesync-claude` (most of `artifact.rs`, `results.rs`, `lib.rs`, `config.rs`, and the end-to-end tests), `crates/sitesync-sdk/src/agent.rs` (the operation table, the argument check, `order show`), `crates/sitesync-live` (the adapters file it writes, and its stand-in host for the Claude adapter), `docs/adapters.md`, the `sitesync-agent-step` skill. The live harness's own calls (`db_whoami`, `db_write`, `delete_artifact`) still name the connector's tools; moving them is a follow-up issue. No new dependency.
