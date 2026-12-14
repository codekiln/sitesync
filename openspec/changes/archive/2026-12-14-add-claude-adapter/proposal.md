# Proposal

## Why

A Claude artifact can be published and read only through the claude-artifacts connector's tools in an AI agent's session. The core already has the agent step: an adapter answers with the tool calls it needs, the agent makes them and saves the raw results, and `sitesync resume` hands the results back. No adapter uses it yet, so a site's `claude` copy cannot be planned, published or pulled. This change adds that adapter and settles the questions the issue left open: how `status` knows which build an artifact holds, how a publish stays conditional, and where a reader's rows live in the artifact's database so a page and the adapter agree.

## What Changes

- A new program, `sitesync-claude`, in its own workspace crate. It never talks to a network: it answers `describe` with `agent: true`, and every other request with exact claude-artifacts tool calls, then turns the saved results into the protocol answer.
  - `status` finds the artifact (the record's `host_id` is its slug; without a record, the user's own artifact with the configured title), checks that it is the user's own and has the configured title, and computes the build digest from the SHA-256 that `list_files` gives for each file. No marker file is published.
  - `publish` reads the artifact again, refuses when its digest is not the plan's `from`, then makes one `publish_files` call that names the staged files by absolute path, with the version it just read as `base_version`. A first publish creates the artifact with the configured title; without a record or a configured slug, `publish` never overwrites an existing artifact. When the page declares no database, the adapter declares the one the reader layout needs. It never changes who can see the artifact.
  - `pull` checks that the artifact's rules keep each reader to their own document, pages through the `readers` database collection with `db_list`, and maps each reader's rows to protocol rows, stamped with the reader's id.
- A documented database layout: one document per reader at `readers/<reader id>`, holding each collection's rows as a list. The reader's id is the document's id, which the artifact's rules let only that reader write.
- Docs: setting up the Claude artifact adapter and its tool allowlist in `docs/adapters.md`, the database layout, the architecture page and the README.

## Capabilities

### New Capabilities

- `claude-adapter`: how the Claude artifact adapter finds an artifact, reports its build digest, publishes conditionally through the agent step, and reads reader rows from the artifact's database.

### Modified Capabilities

- `repository-conventions`: the allowed dependency tree adds the workspace's new crate, `sitesync-claude`.
- `adapter-protocol`: the core refuses an adapters file that lists a tool as both read and write.

## Impact

- New crate `crates/sitesync-claude`, which uses `sitesync-sdk` for strict JSON, SHA-256, the build digest and the protocol's patterns, and the standard library alone.
- `mise run deps:check` allows `sitesync-claude`.
- One change to the core: the adapters file's tool lists may not overlap. No change to the protocol or the browser module. The browser module's storage backend for a Claude artifact, and rows from artifact comments, are left for later.
