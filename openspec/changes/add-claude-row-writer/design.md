# Design

## Decisions

**D1. The writer is reachable only from a test environment.** `createSitesync(env)` turns the writer on only when `env.readerDocumentWrites === true`. The module the pages import builds its environment without that key, so on every published copy `site.readerWriter(collection)` resolves `null`. No meta tag, manifest key or stored value is read for it. A published page that saves rows by whole-document writes can lose rows (D4), so it must not be possible to turn the writer on in this slice, even by mistake. Alternatives: a meta tag or manifest key that defaults to off. Rejected because a published copy could set it, and because nothing has run the writer on a live artifact.

**D2. The writer calls the runtime's `user` and `db` namespaces.** `readerWriter` asks `window.claude.use("user")` for `id()` and `window.claude.use("db")` for the store, each within `USE_WAIT_MS`, and gives no writer when either is missing or the id is not a reader id (`[A-Za-z0-9_]{1,64}`, as `crates/sitesync-claude/src/config.rs` `valid_reader` checks). Each save is `db.doc("readers/" + id).get()`, checks on the snapshot, then `set` of the whole body. These shapes come from the bundled runtime type definitions (`db.d.ts`, `user.d.ts`, runtime contract 0.2.114), not from any recorded result. `set` is chosen over `update` because `update` fails on a missing document and replaces a list wholesale anyway.

**D3. Rows merge by a row id the page chooses.** `write(values, {id, at})` stores `site.storedRow(collection, values)` plus `id` and, when given and well formed, `created_at`. The id is the page's, so a retry after a lost answer reuses it: for an `append` collection a held id means no write; for a `state` collection the row with that id is replaced. Every other row and every other key is copied unchanged from the read. The page never sets `author_id`; `pull` takes the author from the document id.

**D4. `set` is last-writer-wins, and the writer says so instead of guessing around it.** Neither the repository nor the type definitions show a conditional write or an atomic append a page can make. The connector's `db_write` takes `ifVersion` (`crates/sitesync-claude/src/restore.rs`), but only an agent can call it, a page's snapshot carries no version, and no recorded result shows its refusal. So two devices of one reader saving at once can lose a row, as `tests/browser/document.mjs` shows on a synthetic stand-in. This change neither changes the document layout (a per-row key that `update` could merge would change what `pull` reads) nor adds locking (`acquire` is a cooperative lease that expires); each is a separate proposal.

**D5. Refuse rather than repair.** A read with `metadata.fromCache` true is refused with `unavailable`, because a cached copy can be older than another device's write. A body that is not a plain object, a collection that is not a list, or a list holding a non-object row, a row id outside `[A-Za-z0-9_-]{1,64}`, or a repeated id is refused with `failed` and nothing is written, so a damaged document is left for the artifact's owner rather than overwritten. A body over 256 KiB, the store's limit, is refused with `too_large`. A rejected `get` or `set` becomes a `SitesyncError` with the host's text dropped. Writes from one writer run one at a time.

**D6. The chat demo asks for the writer and falls back.** `chat.js` calls `site.readerWriter("messages")`. On every published copy that resolves `null` (D1), so it keeps today's in-memory messages and note. Only a test environment would get a writer.

**D7. The round trip is joined by one committed fixture.** A node test drives the writer against the stand-in, with the reading-list manifest the adapter's end-to-end tests use, and checks the stored document equals `crates/sitesync-claude/tests/fixtures/page-writer-document.json`. A Rust end-to-end test loads that same file as reader `u_fake_writer`'s document in the fake host, runs `sitesync pull --from claude` through the built-in tools' recorded-result path, checks the row arrives once with id `claude:u_fake_writer-<row id>`, host `claude` and author `u_fake_writer`, and checks a second pull changes nothing. This shows the writer's document is one `pull` reads; it does not show anything about concurrent writes or a live artifact.

## Context

The adapter's document layout and the save procedure are in `docs/adapters.md` ("Where readers' rows live") and the `claude-adapter` spec ("Rows come from one document per reader"). The offline limits are in `docs/offline.md`.

## Goals / Non-Goals

**Goals:** a writer whose stored document `pull` reads correctly; refusals tested by name; documentation of the last-writer-wins limit.

**Non-Goals:** turning the writer on for any published copy; a ChatGPT writer; the photos demo; a document layout change; locking; any live run.

## Risks / Trade-offs

- [The runtime's real `db` or `user` shape differs from the type definitions] → The writer gives `null` when a namespace or function is missing, and stays off on published copies until a live check ([#52](https://github.com/codekiln/sitesync/issues/52)) confirms it.
- [The viewer's `id()` differs from the document id `pull` lists] → Unverified; the live check in #52 must compare them before the writer is turned on.
- [A test environment's writer is mistaken for a published feature] → The docs and the chat demo's note say the copy keeps messages until reload.

## Migration Plan

None. Published behaviour does not change.
