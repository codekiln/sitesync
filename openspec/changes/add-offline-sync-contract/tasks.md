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
- [x] 3.2 Add a synthetic test page with made-up messages and channel settings, built with the browser module. Verify: it opens against the fake host on `localhost`.
  - Result: `tests/browser/smoke-site/` is a sitesync site (`sitesync check` passes) with two made-up channels and one message in git and a `settings` state collection kept on the host. Its page reads git's rows with the browser module's `openSite`, writes a message and a channel setting to the fake host, and reads them back after a cursor. It adds no service worker, outbox or local store; group 4 adds those to the browser module. `mise run browser:smoke` opens it on `localhost` against `sitesync-fake-sync-host --site`.
- [x] 3.3 Choose the headless browser driver, run outside the Rust workspace, and write the reason for any package in the pull request. Verify: `mise run deps:check` still passes.
  - Result: `tests/browser/smoke.mjs` drives an installed Chrome through the Chrome DevTools Protocol over Node's own WebSocket, so it adds no package of any kind; design.md, "The browser driver", gives the reason. The smoke case opens the page, writes a message and a setting, checks the host holds each once, reloads, and reads both back, in about 3 seconds. It joins `mise run ci`, since GitHub's hosted Ubuntu runners include Chrome. `mise run deps:check` passes with the workspace's crates alone.
- [x] 3.4 Add the driver steps the remaining cases need: switch the network off and on, close and reopen a tab, open a second tab on the same profile, sign in as another made-up account, and set the fake host's switches between steps. Verify: each step is used by a check in `tests/browser/`, and `mise run browser:smoke` still passes.
  - Result: the driver moved to `tests/browser/driver.mjs`, which `smoke.mjs` and `contract.mjs` share; it still needs no package. `Tab.offline()` and `Tab.online()` are used by "Catching up after a flight" and "Two devices change one setting"; `Tab.close()` and reopening by "The store was replaced"; a second tab on the same profile and `Tab.signIn()` by "Catching up after a flight"; `Host.control()` by all four cases. The test page gained a sign-in form, a saved cursor per account, and one setting held while offline; design.md, "The browser driver", lists the steps. `mise run browser:smoke` passes.
- [x] 3.5 Add the cases the host's contract decides, which need no outbox: "Duplicate delivery" (with `--rows` and a `sitesync pull` through the fake adapter), "Catching up after a flight", "The store was replaced" and "Two devices change one setting". Verify: each passes against the fake host and fails when the fake host is made to break the matching rule.
  - Result: `mise run browser:contract` runs `tests/browser/contract.mjs`, which joins `mise run ci`. Each case runs against a host that keeps the contract and against one given a new `break` switch for the rule it checks (`apply_twice`, `read_from_start`, `accept_any_store`, `ignore_base`); the run fails unless the first passes and the second fails on that rule. All eight runs pass in about 7 seconds. The fake host's tests cover each `break` rule, and the host now decodes `%` escapes in a query, as a browser sends a cursor; `cargo test -p sitesync --test fake_sync_host` runs 36 tests. design.md, "The host-contract cases", gives each case's steps.
- [x] 3.6 Add the outbox cases, which fail until task 4.2 lands: "A message written offline", "A retry keeps the id", "A lost answer", "Reload while offline", "Two tabs reconnect together" and "A write that never reached the host". Verify: each fails for the expected reason against today's browser module.
  - Result: `mise run browser:outbox` runs `tests/browser/outbox.mjs`, which joins `mise run ci`. `tests/browser/expected-failures.json` lists the six cases and the requirement each must fail on; the run prints `xfail`, the requirement and what the page did for each, in about 3 seconds. Today each stops because the send fails and the page keeps nothing. The run fails when a listed case passes, fails for another reason or names no case, and when a case not listed fails; each was checked by editing the list or a case. Task 4.2 deletes an entry to make its case required. The driver gained `Tab.sentWrites()`, which lists every write a tab sent with its answer or error, and `Profile.tab(url, { offlineFrom })`, which opens a page with the network off and stands in for the app shell until task 4.1; the smoke case now uses both. The three browser tasks now depend on one `browser:build` task, so `mise run ci` builds their programs once; with three builds at once, a `sitesync check` hung. design.md, "The outbox cases", gives each case's steps.
- [ ] 3.7 Add the "Conflict recovery" case, which task 4.3 makes pass. Verify: it fails for the expected reason against today's browser module.
- [ ] 3.8 Add the account and upload cases, which task 4.4 makes pass: "Sign-out with unsent writes", "Another account signs in", "Two sites on one origin" and "A photo sent offline". Verify: each fails for the expected reason against today's browser module.
- [ ] 3.9 Add the "Opening the app offline after an update" case, which task 4.1 makes pass. Verify: it fails for the expected reason against today's browser module, and the fixture as a whole runs offline.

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
