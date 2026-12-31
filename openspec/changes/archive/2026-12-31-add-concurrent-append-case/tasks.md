# Tasks

## 1. Fake host

- [x] 1.1 Add `--writes document` to `sitesync-fake-sync-host`: `GET /api/document` and `PUT /api/document` for the `x-fake-author` reader, and `POST /api/write` refused in that mode; document it in the program's header comment. Verify with a test in `crates/sitesync/tests/fake_sync_host.rs` that two writes from one snapshot leave only the second row.
- [x] 1.2 Add the break `append_replaces` to the fake host and to `tests/browser/sample-worker/serve.mjs`. Verify with a fake-host test that an append under the break removes the writer's earlier row.

## 2. Conformance case

- [x] 2.1 Write `tests/browser/append-case.mjs`, the case "Two devices append to one reader document", for both write models, and add it to `contract.mjs` under the rule `append_replaces`. Verify with `mise run browser:contract`: it passes kept and fails on `append_replaces` when broken, against both hosts.
- [x] 2.2 Add `tests/browser/document.mjs`, which runs the case against `--writes document` through `xfail.mjs`; list the case in `expected-failures.json` under the new requirement; add `mise run browser:document` and make `ci` depend on it. Verify with `mise run browser:document`, which prints `xfail` for the case.

## 3. Docs and spec

- [x] 3.1 Correct `docs/offline.md`: the Claude artifact column, the new fixture row, the "A lost answer" row and the case count, with a source for each claim and what the stand-in shows kept apart from what was seen live. Describe the fake host's new mode and break in `docs/adapters.md` where it lists the fake host. Verify with `mise run docs:lint`.
- [x] 3.2 Run `openspec validate --strict add-concurrent-append-case` and `mise run ci`; both pass.

## Workflow follow-up

- Archive the change after the pull request merges, which adds the requirement to `openspec/specs/offline-sync/spec.md`.
