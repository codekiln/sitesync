# Proposal

## Why

A page published with sitesync works only while the reader is online: it reads rows from its host and writes each row straight to the host's store. A collaborative messenger installed as a progressive web app (PWA), sitesync's first consumer of this work, needs to open on a plane, queue the messages a reader writes there, and send them when the network returns, on every host the app is published to. Nothing in sitesync today says what such a page may rely on in the browser, what each host allows, or how queued writes meet the row merge.

## What Changes

This is a research and design increment. Its only product code is one fix to the Claude artifact adapter that a fixture in group 2 showed was needed.

- A design (`design.md`) that decides how a sitesync page works offline: an app shell cached by a service worker, a local store in IndexedDB, a durable outbox of writes with idempotent mutation ids, and a pull of the host's rows after a per-collection cursor. It compares this with conflict-free replicated data types (CRDTs) such as Automerge and Yjs, and states when a site should reach for one.
- The design separates platform behavior proven by primary sources (W3C and WHATWG specifications, MDN, browser vendor documentation) from what each host allows. Every host fact that no primary source or repository fixture proves is marked UNKNOWN, with the live test that would settle it.
- A reader's guide, `docs/offline.md`, with what works offline on each host today, what is unknown, and the contract a page follows.
- A new capability, `offline-sync`, whose requirements state the contract an offline-capable page and a host's store keep, and whose scenarios form a reusable conformance fixture: offline, reload, reconnect, duplicate delivery, conflict recovery, and sign-out.
- Tasks for later increments: the browser module's outbox, the host write contract, and the conformance fixture itself.

The core does not change: it stays offline, std-only and clock-free, and the row merge keeps its rules. An offline write reaches git by the same route as an online one, host first and then `pull`.

## Capabilities

### New Capabilities

- `offline-sync`: the contract between an offline-capable sitesync page, its local store and outbox, and a host's row store: idempotent writes, a per-collection read cursor, how a conflict is detected and shown, the local data a sign-out removes, and the conformance fixture that checks each of these.

### Modified Capabilities

- `claude-adapter`: a key in a row that starts with `_`, such as a version key the page keeps, never becomes a field and never makes the adapter skip the row. Before, only `_schema` was treated this way.

The row merge (`row-merge`), the data repository (`data-repository`) and the other adapters keep their requirements; the design explains why each one already fits.

## Impact

- New files only: this change's artifacts, `docs/offline.md`, and one line in the README's list of guides.
- Synthetic fixtures and tests in `sitesync-chatgpt` and `sitesync-claude`, and the `_` key fix in `crates/sitesync-claude/src/rows.rs`, with its line in `docs/adapters.md`.
- No crate, dependency or CLI change. No live host was used.
