# Design

## Context

`sitesync-chatgpt` pulls readers' rows from one D1 table on a ChatGPT Site. Its settings come from `crates/sitesync-chatgpt/src/config.rs`, and each page is checked in `crates/sitesync-chatgpt/src/rows.rs`. The spec covers paging and authorship but not the table's name or columns. [#200](https://github.com/codekiln/sitesync/issues/200) asks whether a D1 view can stand in for the table; that needs a live check nobody has authorized yet.

## Goals / Non-Goals

**Goals:** write down the table contract the adapter already enforces, with a test behind each scenario.

**Non-Goals:** change the adapter; decide whether a D1 view works.

## Decisions

### D1: Spec only what a test shows

Each scenario matches an existing test: the name rule (`a_table_name_shaped_like_sql_is_refused`), extra columns (`version_and_seq_columns_leave_the_projected_rows_unchanged`), and a missing column (`a_table_without_a_required_column_is_refused`, added by this change because no test covered that refusal). The per-row formats and page checks stay in `docs/adapters.md`, where the existing "Rows come from the Site's rows table" requirement and its tests already cover the parts that matter for security.

### D2: Views stay out of the spec

The adapter reads the configured name and never calls `read_database_overview`, and nothing in the repository reads a view. A view is unsupported until the live check in #200 records whether the Sites tools list it and read it; the spec makes no claim either way.

## Risks / Trade-offs

- The spec repeats what the code does, so a future change to the columns must change both. The test named for each scenario makes a mismatch fail CI.
