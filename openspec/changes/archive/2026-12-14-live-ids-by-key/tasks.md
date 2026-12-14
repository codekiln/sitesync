# Tasks

## 1. Keyed ids

- [x] 1.1 Add `.mise/lib/keyed-ids.pl` and `keyed_ids` and `drop_pages_ids` in `.mise/lib/live-ids.sh`; verify with `mise run live-ids:test`.
- [x] 1.2 Use them in `live-ids:add` and `fixtures:redact`; verify the test adds and redacts a made-up `list_artifacts` and `list_sites` result, takes a record's `host_id` of any shape, and ignores keyed values without an id's form.

## 2. Docs

- [x] 2.1 Update the live-id section of `docs/security.md`; verify `mise run docs:lint` and `mise run ci`.

## Workflow follow-up

- Archive this change after the pull request passes CI.
