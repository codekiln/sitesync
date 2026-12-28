# Tasks

## 1. Research and design (this increment)

- [x] 1.1 Check each platform claim against W3C and WHATWG specifications, MDN and browser vendor documents, and record the sources in design.md's "What the platform guarantees" table. Verify: every row cites a primary source.
- [x] 1.2 Record what each host allows, marking each fact no primary source or repository fixture proves as UNKNOWN with the live check that settles it. Verify: design.md's "What each host allows" table has no unsourced fact.
- [x] 1.3 Run the synthetic probe in `probe/` against a local static server in headless Chrome and record what it proves and what it could not show. Verify: design.md's "A local probe" section.
- [x] 1.4 Compare the outbox and cursor approach with Automerge and Yjs against the row merge, and state when a CRDT is worth it. Verify: design.md D1.
- [x] 1.5 Write the `offline-sync` spec, whose scenarios are the conformance fixture. Verify: `openspec validate add-offline-sync-contract --strict` passes.
- [x] 1.6 Write `docs/offline.md` for site owners and link it from the README's list of guides. Verify: the `assess-readme-style` and `assess-readme-purpose` skills report nothing left to fix.

## 2. Settle the host unknowns offline

- [x] 2.1 Check whether `sitesync-chatgpt` accepts a `rows` table with added `version` and `seq` columns, by adding a fixture with those columns to `crates/sitesync-chatgpt/tests/fixtures`. Verify: `cargo test -p sitesync-chatgpt` shows the pull reads the same rows with and without the columns.
  - Result: accepted with no change. `rows-with-version-columns.json` and `rows-without-version-columns.json` give the same protocol rows and the same git files; see design.md, "Fixture results". This says what the adapter does, not what a live Site stores.
- [x] 2.2 Check whether a Claude artifact row may carry a version key the page writes, as `_schema` does today, by adding a fixture row with it. Verify: `cargo test -p sitesync-claude` shows the key never becomes a field and the row is not skipped.
  - Result: the fixture first failed. `_version` became a field, and a `_` key holding a list or object made the adapter skip the row. The adapter now skips every key that starts with `_`, which no field name can, and the `claude-adapter` delta spec states it; see design.md, "Fixture results".

## 3. The conformance fixture

- [x] 3.1 Add a std-only fake host binary beside `sitesync-fake-adapter` that keeps the write and cursor contract and can drop an answer, deliver twice, change a row, and change its store identity. Verify: its own tests cover each switch.
  - Result: `sitesync-fake-sync-host`, in `crates/sitesync/src/bin/sitesync-fake-sync-host.rs`, listens on `127.0.0.1` only and serves an optional site folder on the same origin. `cargo test -p sitesync --test fake_sync_host` runs 29 tests: the contract (one row per mutation id, a `state` write only against the version seen, reads after a cursor across pages), each switch (`drop_answers`, `deliver_twice`, `change`, `new_store`), the `--rows` file a pull reads, and the refused requests. design.md, "The fake host", says how the browser fixture drives it.
- [ ] 3.2 Add a synthetic test page with made-up messages and channel settings, built with the browser module. Verify: it opens against the fake host on `localhost`.
- [ ] 3.3 Choose the headless browser driver, run outside the Rust workspace, and write the reason for any package in the pull request. Verify: `mise run deps:check` still passes.
- [ ] 3.4 Turn each `offline-sync` scenario into one fixture case. Verify: the fixture runs offline and fails when the fake host breaks the matching rule.

## 4. The browser module

- [ ] 4.1 Add the app shell service worker, caching by build stamp. Verify: the "Opening the app offline after an update" case passes.
- [ ] 4.2 Add the per-account IndexedDB store, the outbox with mutation ids, and the single sender across tabs. Verify: the offline, reload, duplicate delivery and two-tab cases pass.
- [ ] 4.3 Add reading after a cursor and the conflict view. Verify: the catch-up, store-replaced and conflict recovery cases pass.
- [ ] 4.4 Add sign-out with send or save of unsent writes, and uploads sent before their rows. Verify: the sign-out, second account, two sites and photo cases pass.

## 5. Host contracts

- [ ] 5.1 Write the ChatGPT Site Worker's part of the contract in `docs/adapters.md`, with a sample Worker route. Verify: the fixture passes against a local copy of the route.
- [ ] 5.2 Document the Claude artifact's partial support and its limits in `docs/offline.md`. Verify: the guide names each fixture case the artifact cannot pass.

## Workflow follow-up

- The live checks for each UNKNOWN in design.md run outside this repository, under `sitesync-live`'s rules, and their results enter the repository only through `mise run fixtures:redact`.
- At archive, point `docs/offline.md`'s links at the archived design and at `openspec/specs/offline-sync/spec.md`.
- Later increments may split groups 2 to 5 into changes of their own.
