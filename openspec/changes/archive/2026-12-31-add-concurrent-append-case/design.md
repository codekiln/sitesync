# Design

## Context

See proposal.md, "Why". The conformance fixture in `tests/browser/` has two runners. `contract.mjs` runs each host-contract case against two hosts, each kept and with one rule broken on purpose, and the broken run must fail on that rule. `xfail.mjs` runs the browser-module cases against the kept fake host and holds them to `expected-failures.json`, which names each case that must fail today and the requirement it must fail on. Neither has a host that saves a reader's rows as one whole document, the model `docs/adapters.md` "Where readers' rows live" describes for a Claude artifact, so no case can show what that model loses.

No repository source shows a Claude artifact's database offering an atomic append or a conditional write. A recorded listing shows a `version` per document (`crates/sitesync-claude/tests/fixtures/builtin-db-list.txt`); whether a write can be made conditional on it is unverified, as `docs/offline.md` already says.

## Goals / Non-Goals

**Goals:**

- One case, written once, that passes against a host with an atomic append and fails against a whole-document host, and whose failure the fixture records as that host's known limit rather than as a broken build.
- Show that the case catches a host that breaks the append rule, as every other contract case does.
- Correct every claim in the docs and specs that read-back makes concurrent `append` rows safe on a Claude artifact.

**Non-Goals:**

- Conditional updates to `state` rows. "Two devices change one setting" keeps that rule, and this change leaves it alone.
- Any change to a real adapter, the browser module, the SDK, the CLI or row merging.
- Any run against a live artifact.

## Decisions

### D1. One OpenSpec change, not a spec-only edit

The change adds a requirement to `offline-sync`, a new fake-host mode, a new case file and a CI task. A spec-only edit would leave the code and the requirement without a shared record of why. The change is small, so it is one change with one delta.

### D2. The stand-in is a mode of the fake host

`sitesync-fake-sync-host --writes document` serves `GET /api/document?collection=C`, the signed-in reader's rows of C with no version, and `PUT /api/document?collection=C`, which replaces them with the body's rows. It refuses `POST /api/write`, so a page on it cannot append atomically. It keeps the row store underneath, so `GET /api/changes` and `--rows` still report what the host holds, which the case and a pull read as the record.

Alternative: a separate Node stand-in. Rejected: the fake host already owns sign-in through `x-fake-author`, the rows file and the test harness, and a second host would copy all three. A Rust mode keeps the std-only rule, since the fake host is part of the `sitesync` crate.

### D3. The case lives in one module and two runners use it

`tests/browser/append-case.mjs` exports the case. It takes the write model, `rows` or `document`, and a check function, so `contract.mjs` throws its `RuleBroken` for the rule `append_replaces` and `document.mjs` throws `xfail.mjs`'s `RuleMissing` for the new requirement. The sequence is the same in both: both devices read, A writes and reads back, B writes and reads back, and the host must hold both rows. Only the device's write differs, as it would on a real page: on a `rows` host it sends one write with its mutation id; on a `document` host it sends the rows it read plus its own.

The two devices are two browser profiles, signed in as the same made-up reader, so they share no storage. The runners pass the browser to the case so it can open the second profile.

### D4. The broken rule is `append_replaces`

Against the fake host and the sample route, the broken run makes an append remove the writer's other rows in the collection before adding its own, which is what a whole-document write from a stale snapshot does. In the sample route the break is a text change to `sync.mjs`, like the other breaks, adding a `DELETE` of the writer's rows before the insert.

### D5. The stand-in's failure is recorded in `expected-failures.json`

`document.mjs` runs through `runCases`, so `expected-failures.json` lists `"document.mjs": {"Two devices append to one reader document": "A confirmed append row survives another device's write"}`. If the stand-in ever kept both rows, the run would fail and say to delete the entry, as for every other listed case. This marks the case as a limit of the host model, not of the browser module, so the header of `xfail.mjs` is changed to say a listed case can also be a known host limit.

### D6. What the docs claim

`docs/offline.md` gains a fixture row for the case: on a Claude artifact it is partial. The stand-in shows a whole-document write loses `a`; nothing has been observed on a real artifact. It holds only if an atomic append or a conditional write is checked live, and that check is listed as open, outside this repository. The "Queue a reader's writes offline" cell and the "A lost answer" row say read-back does not prove delivery when two devices write. The case count rises from 16 to 17.

The archived design's D5 sentence "For `append` rows this converges" stays as written, since an archived change records what was decided then. `docs/offline.md` says this change supersedes it. `openspec/specs/claude-adapter/spec.md` and `docs/adapters.md` make no such claim; `docs/adapters.md` changes only where it describes the fake host's modes.

## Risks / Trade-offs

- [The stand-in may not match a real artifact's database] → The docs say the stand-in models only the documented read-change-write save, and that nothing has been observed live. The live check is listed as open.
- [The `append_replaces` break also loses rows when writes are not concurrent] → The case checks only that the host keeps both rows, which every append host must, so a broader break still fails on that rule.
- [A `DELETE` in the sample route's broken copy moves the sequence backward] → Only the broken run uses it, and the case reads every row from the start.
