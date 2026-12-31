# Tasks

## 1. Stand-in

- [x] 1.1 Add a `db` and `user` stand-in to `tests/js/stand-ins.mjs`, modeled on the runtime's type definitions: frozen snapshots with `exists`, `data()` and `metadata.fromCache`, a whole-document `set`, a record of every path read and written, and hooks to answer from cache or reject a call; verify with `node --test tests/js/`.

## 2. Writer

- [x] 2.1 Add `site.readerWriter(collection)` and its `write(values, {id, at})` to `site/shared/sitesync.js`, on only when `env.readerDocumentWrites === true`, per design D1 to D5; verify `tests/js/claude-row-writer.test.mjs` covers: off through the pages' module, off on another host or access, no viewer id, own row written, existing rows and other keys kept, append retry writes nothing, state row replaced, bad row id refused, cached read refused, hostile documents refused, too large refused, a rejected `set` reported and a retry writing once, and only `readers/<own id>` touched.
- [x] 2.2 Make `site/chat/chat.js` ask for the writer for `messages` and keep its in-memory messages when it gets none; verify `mise run site:build` and the existing tests still pass.

## 3. Round trip

- [x] 3.1 Add a node test that writes a row with the stand-in on the reading-list manifest and checks the stored document equals `crates/sitesync-claude/tests/fixtures/page-writer-document.json`; verify with `node --test tests/js/`.
- [x] 3.2 Add an end-to-end test in `crates/sitesync-claude/tests/e2e.rs` that loads that fixture as a reader's document, pulls through the built-in tools, checks the row arrives once with the right id, host and author, and that a second pull changes nothing; verify with `cargo test -p sitesync-claude --test e2e`.

## 4. Documentation

- [x] 4.1 Update `docs/adapters.md` ("Where readers' rows live"), `docs/offline.md` (lost answer and two devices), `docs/make-your-own-copy.md` and `README.md` to say what the writer does, that `set` is last-writer-wins, why the writer is off on published copies, and what was and was not verified; run `assess-readme-style` and `assess-readme-purpose` and resolve what they report.

## 5. Integration

- [x] 5.1 Run `openspec validate add-claude-row-writer --strict`, `mise run live-ids:scan` and `mise run ci`, and verify all pass.

## Workflow follow-up

- Archive the change in a follow-up pull request after this one merges.
- [#52](https://github.com/codekiln/sitesync/issues/52) and the concurrent-append case stay open.
