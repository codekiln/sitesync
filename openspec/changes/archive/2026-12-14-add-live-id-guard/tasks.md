# Tasks

## 1. Live-id list and hooks

- [x] 1.1 Write `.mise/lib/live-ids.sh` with the list path, the shapes and the fake test; verify with `mise run live-ids:test`.
- [x] 1.2 Add `live-ids:add`; verify the test plants a record and finds its slug once after two runs, and no Pages id.
- [x] 1.3 Add `live-ids:staged` and `live-ids:check` and the `live-ids` steps in `lefthook.yml`; verify the test stops a staged file and a message, matches a pattern-like id as text, and skips without a list.

## 2. Redaction and the shape check

- [x] 2.1 Add `fixtures:redact`; verify the test shows stable fakes and a refusal when a listed id survives.
- [x] 2.2 Add `live-ids:scan` and `.mise/lib/fake-ids.txt`, and add `live-ids:scan` and `live-ids:test` to `ci`; verify the test fails on a planted slug and `mise run live-ids:scan` passes on the tree.
- [x] 2.3 Replace the realistic slug in `crates/sitesync-claude/src/config.rs` with an obviously fake one; verify `mise run test`.

## 3. Rule and docs

- [x] 3.1 Add the rule to `.rulesync/rules/overview.md` and run `rulesync generate`; verify `mise run rulesync:check`.
- [x] 3.2 Add a section to `docs/security.md`; verify `mise run docs:lint`.

## Workflow follow-up

- Archive this change after the pull request passes CI.
