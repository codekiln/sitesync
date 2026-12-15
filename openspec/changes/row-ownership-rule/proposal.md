# Proposal

## Why

A pull from one host must leave every row it did not read untouched: rows a person wrote in git, and rows that came from any other host. The merge keeps that rule today, but the `row-merge` spec states it only for other hosts' rows, no test names it, and nothing in the code or the guides points a person changing the merge at it. A change to the `state` merge could drop git's rows, or another host's row that shares a local id, and every test would still pass.

## What Changes

- The `row-merge` requirement "The core stamps the origin" names both kinds of row a pull leaves unchanged, git's own and every other host's, and gains a scenario with a row written in git and two hosts that use the same local row id.
- A test named for that scenario runs a complete `state` pull that changes the selected host's row, and checks that the git row and the other host's row come through unchanged.
- The doc comment on the merge function links the requirement.
- The architecture guide traces a reader's submission from the page, through the host and the adapter, to the line in the `data/` diff.
- The project instructions tell a person who changes the merge to name the `row-merge` requirement the change affects and run its tests. `AGENTS.md` is regenerated from the rules source.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `row-merge`: the requirement "The core stamps the origin" states that a pull leaves rows written in git unchanged, as well as other hosts' rows, and adds a scenario for two hosts with the same local id.

## Impact

- `openspec/specs/row-merge/spec.md` after archive.
- `crates/sitesync-sdk/src/merge.rs` (doc comment only) and `crates/sitesync-sdk/tests/merge.rs` (one new test).
- `docs/architecture.md`, `docs/rows.md`.
- `.rulesync/rules/overview.md`, and the `AGENTS.md` generated from it.
- No change to the merge's behavior, the protocol or any adapter.
