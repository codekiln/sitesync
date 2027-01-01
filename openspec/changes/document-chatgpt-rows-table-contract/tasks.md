# Tasks

## 1. Test

- [x] 1.1 Add `a_table_without_a_required_column_is_refused` to `crates/sitesync-chatgpt/src/rows.rs`: for each required column, remove it from a synthetic result with fake ids and check the error names it; verify with `cargo test -p sitesync-chatgpt --lib rows::`.

## 2. Spec scenarios and the tests that show them

- [x] 2.1 "A table name shaped like SQL": `a_table_name_shaped_like_sql_is_refused` in `crates/sitesync-chatgpt/src/config.rs`.
- [x] 2.2 "A table without a required column": `a_table_without_a_required_column_is_refused` in `crates/sitesync-chatgpt/src/rows.rs`.
- [x] 2.3 "A table with extra columns": `version_and_seq_columns_leave_the_projected_rows_unchanged` in `crates/sitesync-chatgpt/src/rows.rs`.

## 3. Documentation

- [x] 3.1 Add "What `pull` requires of the table" to "The rows table" in `docs/adapters.md`: name rule, required columns and each row's format, ignored columns, page checks and how each fails, and a note that a D1 view is unsupported until the live check in #200; change "numbers" to "whole numbers" for `data`.

## 4. Integration

- [x] 4.1 Run `openspec validate document-chatgpt-rows-table-contract --strict`, `mise run live-ids:scan` and `mise run ci`, and verify all pass.

## Workflow follow-up

- Archive the change in a follow-up pull request after this one merges.
- #200 stays open for its live check.
