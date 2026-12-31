# Design

## Decisions

**D1. The writer is reachable only from a test environment.** `createSitesync(env)` gives a ChatGPT writer only when `env.hostRowWrites === true`. The module the pages import builds its environment without that key, so on every published copy `site.hostWriter(collection)` resolves `null` and asks the Site nothing. Two facts the writer depends on are unverified: that a Site adds `oai-authenticated-user-id` for a signed-in reader and drops one a browser sends, and how a Worker's D1 binding behaves (the route's `batch` atomicity and `meta.changes` come from the stand-in in `tests/browser/sample-worker/d1.mjs`). Alternatives: a meta tag or manifest key that defaults to off. Rejected, as in the Claude writer's design, because a published copy could set it before a live run has checked either fact.

**D2. The chat demo's ChatGPT build stays static.** `site/chat` has no `worker/`, so `site:build --copy chatgpt` keeps writing a static Sites project and no write route ships on a published copy. Shipping the route with the page writer off was rejected: a published route would accept writes from any signed-in reader whose identity nobody has checked.

**D3. Each row belongs to the writer the host signed in.** The route takes the writer only from the host's header, never from the body. `sitesync_mutations` is keyed by `(member_id, mutation)`, so a repeated mutation id is found only among the writer's own; another writer's use of the same id finds nothing. A `state` change applies only `WHERE member_id = writer AND version = base`. An `append` row's id stays its mutation id, so git's id is `chatgpt:<mutation>` as before; when that id is another writer's row, the write is refused with `409` and writes nothing. Alternative: make an append row's id `<writer>-<mutation>`. Rejected because it changes the ids `pull` brings into git and the id the page already knows.

**D4. Who reads a row follows the manifest.** `routeCollections(manifest, copy)` lists each collection whose entry on the copy is `write`, with its kind and whether it is shared. A collection is shared unless the manifest keeps it private: in a site with `data`, a collection without `publish: true` is private, as `docs/data-repository.md` describes for git. `GET /api/changes` needs a signed-in reader and, in a private collection, answers only that reader's rows; a `409` shows the current row only when the reader may read it. A collection given to the route by kind alone is private, so a mistake hides rows rather than showing them.

**D5. The page's account is opaque.** The outbox is named for an account (`openLocal`). The page asks `GET /api/account`, which answers the SHA-256 of the store's identity and the reader's host id, with `Cache-Control: no-store`. The page never holds the host's id, and a new store gives a new account. Alternative: the host id itself. Rejected as more than the page needs.

**D6. The writer reuses the outbox and maps the route's answers.** `site.hostWriter` opens `site.openLocal({account, send})`. `send` posts the outbox's write body unchanged, same-origin JSON. `200` with a row confirms the write; `409` and any other `4xx` are refusals the outbox keeps for the reader, with the host's error cut to 200 characters; `401`, a `5xx`, a network failure or an answer that is not JSON throws, so the outbox sends again with the same mutation id. `write(values, {id, base, at})` adds `site.storedRow` fields and flushes; `sent(mutation)` says whether the Site confirmed it.

**D7. Fail closed, and say nothing.** Without the host's identity the route answers `401`; without the database binding, `503`; in both cases before any statement runs. The route has no log call, and a test checks that writes, refusals, reads and the account route write nothing to the console.

**D8. The round trip is joined by one committed fixture.** `tests/js/chatgpt-row-writer.test.mjs` drives the page writer for two made-up readers, with one lost answer, against the route on the stand-in, and checks the rows table equals `crates/sitesync-chatgpt/tests/fixtures/page-writer-rows.json`. `rows_the_page_writer_stored_arrive_once_through_pull` in `crates/sitesync-chatgpt/tests/e2e.rs` answers `read_database_table_rows` with that file and checks each row arrives once as `chatgpt:<mutation>`, host `chatgpt`, with its writer as author, and that a second pull changes nothing.

## Context

The route's contract is in `docs/adapters.md`, "The offline write and read routes", and the rows table `pull` reads in "The rows table". The outbox is `openLocal` in `site/shared/sitesync.js`.

## Goals / Non-Goals

**Goals:** rows bound to the host's writer; reads limited by the manifest; a writer whose rows `pull` reads once; tests for each refusal.

**Non-Goals:** turning the writer on for any published copy; shipping a Worker in the chat build; reactions, presence or the photos demo; any live run.

## Risks / Trade-offs

- [A Site does not add the identity header, or passes one the browser sent] → The writer stays off; the live check under #51 must show a signed-in write's header and that a browser-sent `oai-` header is dropped before the writer is turned on.
- [A real D1 batch is not atomic, or reports `meta.changes` differently] → Off as above; the same live check records one write and its retry through `mise run fixtures:redact`.
- [The store's write counter shows other readers' activity in a private collection] → A cursor's sequence number counts every row of the store; it carries no row content. Accepted for this sample.
- [The in-memory outbox in the node tests differs from `openLocal`] → It keeps `openLocal`'s retry rule only; the real outbox's retries already run against the sample route in `mise run browser:contract`.

## Migration Plan

None. Published behaviour does not change. A Site that already ran the earlier sample route would need its `sitesync_mutations` table rebuilt with `member_id`; none is known.
