# Tasks

## 1. State and test the rule

- [x] 1.1 Add the test `a_complete_pull_from_one_host_keeps_git_rows_and_another_hosts_row_with_the_same_id` to `crates/sitesync-sdk/tests/merge.rs`: a `state` collection with a git row, `claude:r1` and `chatgpt:r1`, and a complete pull from `claude` that changes `r1`. Verify with `cargo test -p sitesync-sdk --test merge`.
- [x] 1.2 Link the `row-merge` requirement "The core stamps the origin" from the doc comment on `merge::merge`, and say in `docs/rows.md` that a pull leaves rows written in git unchanged too. Verify by reading the comment and `cargo doc` building with no warning.

## 2. Guides

- [x] 2.1 Add to `docs/architecture.md` a trace of a reader's submission from the page through the host and the adapter to the `data/` diff. Verify by checking each step against `docs/adapters.md` and `docs/rows.md`.
- [x] 2.2 Add to `.rulesync/rules/overview.md` that a change to row merging names the `row-merge` requirement it affects and runs `cargo test -p sitesync-sdk --test merge`; regenerate with `rulesync generate`. Verify with `rulesync generate --check` and `mise run ci`.

## Workflow follow-up

- Sync the delta into `openspec/specs/row-merge/spec.md` and archive the change after the implementation merges.
