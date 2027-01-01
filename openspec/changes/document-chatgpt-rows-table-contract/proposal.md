# Proposal

## Why

[#200](https://github.com/codekiln/sitesync/issues/200) asks whether a ChatGPT Site's rows can come from a D1 view instead of a table. Before that live check runs, the `chatgpt-adapter` spec should say what `pull` already requires of the table `SITESYNC_CHATGPT_TABLE` names. Today the spec says `pull` reads "the configured D1 table" but gives neither the name rule nor the columns, so a reader cannot tell what a table, or a view, would have to provide.

## What Changes

- The `chatgpt-adapter` spec gains two requirements that state the current contract: the name rule for the binding and table, and the seven columns a page must list, that a missing column stops the pull, and that other columns are ignored.
- `docs/adapters.md`, "The rows table", gains the same contract with each column's format, the page checks and how each one fails, and corrects "numbers" to "whole numbers" for a row's `data`.
- One unit test in `crates/sitesync-chatgpt/src/rows.rs` shows that a page missing any required column is refused. No behavior changes.
- Views stay unsupported and undocumented as working or failing until the live check in #200 records whether the Sites tools list a view and read it.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `chatgpt-adapter`: adds requirements for the rows table's name and columns, which the adapter already enforces.

## Impact

- `openspec/specs/chatgpt-adapter/spec.md` (after archive), `docs/adapters.md`, `crates/sitesync-chatgpt/src/rows.rs` (tests only).
- The `sitesync-chatgpt` program, the SDK and the CLI do not change.
- #200 stays open: its live check needs an authorized synthetic Site.
