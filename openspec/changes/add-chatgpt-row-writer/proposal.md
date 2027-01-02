# Proposal

## Why

No demo page saves a reader's row on a ChatGPT Site: `site/chat/chat.js` keeps new messages in memory, so [#51](https://github.com/codekiln/sitesync/issues/51), the live check of a private reader submission from publish to git, cannot pass even in a live run ([#273](https://github.com/codekiln/sitesync/issues/273)). A Site's own Worker can keep the offline write contract with a conditional insert, as the sample route in `tests/browser/sample-worker/sync.mjs` does, but that route kept every mutation id in one list for all readers: reader B sending reader A's mutation id got A's row back, and B's write was dropped as already saved.

Nothing in the repository shows how a live Site identifies its reader or how its Worker's database binding behaves. The `oai-authenticated-user-id` header comes from the adapter's design, and the live test's rows were added by a migration, never by a Worker. A writer that published copies turn on would rest on that unverified identity.

## What Changes

- The sample Worker route binds each row to the writer the host signed in: it looks up a repeated mutation id only among that writer's own, changes only that writer's rows, and answers a conflict with another reader's row only when the collection is shared.
- The route's read, `GET /api/changes`, needs a signed-in reader, and in a private collection answers only that reader's rows. A new `GET /api/account` answers an opaque id for the page's local store, never the host's id, and is not cached.
- The route refuses, writing nothing, a request without the host's identity or without the database binding, and writes nothing to a log.
- The browser module gains `site.hostWriter(collection)`, a writer that keeps each write in the reader's outbox and sends it to the Site's write route. It is off on every published copy: only a test's environment turns it on.
- The chat demo asks for the writer after the Claude one; on every published copy it gets none and keeps today's in-memory messages. The chat demo's ChatGPT build stays static, with no Worker.
- A node test records the rows two made-up readers' pages stored as a fake-id `read_database_table_rows` result; a Rust test pulls it: each row arrives once from the ChatGPT copy, and a second pull changes nothing.
- `docs/adapters.md` and `docs/offline.md` say what the writer does, why it is off, and the live check under #51 that would turn it on.

## Capabilities

### New Capabilities

- `chatgpt-row-writer`: how a page on a ChatGPT Site saves a reader's row through its outbox to the Site's Worker, how that Worker binds each row to its writer and who may read it, and when the writer may be on.

### Modified Capabilities

None. The rows table `pull` reads, in `chatgpt-adapter`, and the host contract in `offline-sync` keep their requirements; this change narrows how the sample route meets them.

## Impact

- `tests/browser/sample-worker/sync.mjs`, `serve.mjs`; `tests/browser/driver.mjs` and `tests/browser/smoke-site/smoke.js` send the made-up reader on reads.
- `site/shared/sitesync.js`, `site/chat/chat.js`.
- `tests/js/sample-worker-sync.test.mjs`, `tests/js/chatgpt-row-writer.test.mjs`, `crates/sitesync-chatgpt/tests/e2e.rs` and the fixture `crates/sitesync-chatgpt/tests/fixtures/page-writer-rows.json`.
- No change to the SDK, the CLI, row merging, any adapter program or any build. No package.
- #51 stays open for the live run.
