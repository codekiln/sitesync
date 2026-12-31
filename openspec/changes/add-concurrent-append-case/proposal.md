# Proposal

## Why

On a host whose page saves a row by reading the reader's whole document, changing it and writing it back, two devices of one reader can both start from the same snapshot. Device A writes `[a]` and reads back `[a]`; device B writes from its older snapshot and reads back `[b]`. Each device sees its own write, the host keeps only `b`, and `a` is lost. The offline sync design says the Claude artifact's re-read-and-resend plan "converges" for `append` rows (`openspec/changes/archive/2026-12-29-add-offline-sync-contract/design.md`, D5). That sequence shows it does not, and no conformance case checks it. Issue #218 asks for that case next.

## What Changes

- A new conformance case, "Two devices append to one reader document", in `tests/browser/`. Two browser profiles, signed in as one made-up reader, both read the reader's rows, then append one message each, one after the other, and each reads back. The case passes when the host keeps both messages.
- The case runs in `tests/browser/contract.mjs` against `sitesync-fake-sync-host` and the sample ChatGPT Site route, kept and with one rule broken on purpose, `append_replaces`: an append removes the writer's other rows in that collection. Against the broken host the case must fail on that rule.
- `sitesync-fake-sync-host` gains a whole-document mode, `--writes document`, a synthetic stand-in for a host with no atomic append and no conditional write. In that mode a page reads and replaces the reader's whole document, and `POST /api/write` is refused.
- A new case file, `tests/browser/document.mjs`, runs the same case against that stand-in through `tests/browser/xfail.mjs`, and `tests/browser/expected-failures.json` lists the case as a known host limit that must fail on the new requirement. A new task, `mise run browser:document`, runs it in CI.
- `docs/offline.md` says a Claude artifact is partial for concurrent `append` rows until an atomic append or conditional write is checked on a live artifact, keeps what the stand-in shows apart from what was seen on a real artifact (nothing, for this case), and lists that live check as open, outside this repository.
- Conditional updates to `state` rows stay in their own case, "Two devices change one setting".

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `offline-sync`: a new requirement that a host keeps every `append` row it confirmed when two devices of one reader write from the same snapshot, and that a page does not take reading back its own write as proof of that on a host without an atomic append or a conditional write.

## Impact

- `crates/sitesync/src/bin/sitesync-fake-sync-host.rs` and its test, `crates/sitesync/tests/fake_sync_host.rs`.
- `tests/browser/`: `contract.mjs`, `xfail.mjs`, `expected-failures.json`, the new `document.mjs` and a shared case module, and `sample-worker/serve.mjs` for the new break.
- `.mise/tasks/browser/document` and the `ci` task's dependencies.
- `docs/offline.md`, `docs/adapters.md` where it describes the fake host, and `openspec/specs/offline-sync/spec.md` when the change is archived.
- No change to the SDK, the CLI, row merging or any real host adapter. No package.
