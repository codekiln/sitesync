# Tasks

## 1. Route

- [x] 1.1 Bind each row to its writer in `tests/browser/sample-worker/sync.mjs`: mutation ids keyed by writer, `state` changes only to the writer's rows, a conflict shows a row only when the reader may read it, per design D3 and D4; verify the new tests in `tests/js/sample-worker-sync.test.mjs` (two writes, lost answer, replayed id, other reader's row) pass with `node --test tests/js/`.
- [x] 1.2 Add `routeCollections`, sign-in and ownership on `GET /api/changes`, and `GET /api/account`, per D4, D5 and D7; verify the tests for private and shared reads, `routeCollections`, the opaque account, a missing binding, a missing identity and no console output pass.
- [x] 1.3 Keep the local runner, the fixture's switches and the browser cases working with sign-in on reads; verify `mise run browser:contract`, `browser:smoke`, `browser:outbox`, `browser:local` and `browser:document` pass.

## 2. Page writer

- [x] 2.1 Add `site.hostWriter(collection)` to `site/shared/sitesync.js`, on only when `env.hostRowWrites === true`, per D1, D5 and D6; verify `tests/js/chatgpt-row-writer.test.mjs` covers: off through the pages' module, off on another host or collection, the opaque account, no account and no binding, one mutation id twice, two writes, a retry after a lost reply, a forged writer, a refusal kept and a `503` kept to send again.
- [x] 2.2 Make `site/chat/chat.js` ask for the ChatGPT writer after the Claude one and keep in-memory messages when it gets none, with the chat build left static (D2); verify `mise run site:build-test` and the test that `site/chat` holds no Worker.

## 3. Round trip

- [x] 3.1 Record the rows two readers' pages stored as `crates/sitesync-chatgpt/tests/fixtures/page-writer-rows.json` and check it in the node test; verify with `node --test tests/js/chatgpt-row-writer.test.mjs`.
- [x] 3.2 Add `rows_the_page_writer_stored_arrive_once_through_pull` to `crates/sitesync-chatgpt/tests/e2e.rs`; verify with `cargo test -p sitesync-chatgpt --test e2e`.

## 4. Documentation

- [x] 4.1 Update `docs/adapters.md` (the offline routes and how a page saves a row) and `docs/offline.md` to say what the writer and route do, why the writer is off, and the live check under #51 that would turn it on; verify `mise run docs:lint` passes.

## 5. Integration

- [x] 5.1 Run `openspec validate add-chatgpt-row-writer --strict`, `mise run live-ids:scan` and `mise run ci`, and verify all pass.

## Workflow follow-up

- Archive the change in a follow-up pull request after this one merges.
- [#51](https://github.com/codekiln/sitesync/issues/51) stays open for the live run.
