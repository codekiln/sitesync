## ADDED Requirements

### Requirement: The rows table's name

The adapter SHALL accept a `SITESYNC_CHATGPT_BINDING` or `SITESYNC_CHATGPT_TABLE` value only when it is 1 to 64 letters, digits or `_` and does not start with a digit, SHALL use `DB` and `rows` when the value is empty or unset, and `pull` SHALL read the configured table by that name with `read_database_table_rows`.

#### Scenario: A table name shaped like SQL

- **WHEN** `SITESYNC_CHATGPT_TABLE` is `rows; DROP TABLE rows`, `1rows` or `a-b`
- **THEN** the adapter refuses its settings and asks for no tool call

### Requirement: The rows table's columns

`pull` SHALL refuse a page whose column list lacks any of `collection`, `id`, `member_id`, `member_name`, `data`, `created_at` and `updated_at`, and SHALL map the rows of a page with other columns as it maps the same rows without them.

#### Scenario: A table without a required column

- **WHEN** a `read_database_table_rows` result's column list lacks any one of the seven required columns
- **THEN** the adapter answers `ok:false` with an error that names the missing column

#### Scenario: A table with extra columns

- **WHEN** a page of a table that also has `mutation`, `version` and `seq` columns holds the same rows as a page of a table without them
- **THEN** both pages give the same rows, ids and next offset
