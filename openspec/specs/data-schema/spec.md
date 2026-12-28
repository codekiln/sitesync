# data-schema Specification

## Purpose

Let a site change the shape of its rows without losing any: the stored rows say which schema they follow, a check compares a rewritten rows file with the one before it, and a row a host still holds in an old shape is left whole.

## Requirements

### Requirement: The manifest and the stored rows each carry a schema number

The manifest SHALL accept an optional `schema`, a positive integer that is 1 when absent. The stored rows' schema SHALL be the `schema` in `sitesync-data.json`, in the data root or, for a site without `data`, in the site folder, and 1 when a site without `data` has no such file. `check`, `pull`, `plan` and `apply` SHALL refuse a site whose two numbers differ and SHALL say which is behind.

#### Scenario: Stored rows behind the manifest

- **WHEN** the manifest says `"schema": 3` and `sitesync-data.json` says `"schema": 2`
- **THEN** `pull` exits 2, writes nothing, and says the rows are at schema 2

#### Scenario: A manifest behind the stored rows

- **WHEN** the manifest says `"schema": 2` and `sitesync-data.json` says `"schema": 3`
- **THEN** `plan` exits 2 and says the site's checkout is behind its rows

#### Scenario: A schema that is not a number

- **WHEN** the manifest says `"schema": "2"` or `"schema": 0`
- **THEN** `check` refuses the manifest

### Requirement: A migration is checked against the commit before it

`sitesync check --migrated-from REV` SHALL compare the rows files and `sitesync-data.json` at commit `REV` of the checkout that holds the rows with the working files, SHALL write nothing, and SHALL report a problem and exit 1 when the schema number is not exactly one above the number at `REV`, or when the working files fail `check`.

#### Scenario: Two schema numbers at once

- **WHEN** `REV` holds schema 2 and the working files hold schema 4
- **THEN** the check reports that a migration raises the schema by one, and exits 1

#### Scenario: A rewritten file that breaks the manifest

- **WHEN** a rewritten row holds a field the manifest does not declare
- **THEN** the check reports one row that breaks the manifest and exits 1

### Requirement: A migration keeps every row and its identity

The migration check SHALL report a row present at `REV` and absent from the working files unless given `--allow-removal`, a row or tombstone present now and absent at `REV`, a tombstone present at `REV` and absent now, and a row whose `id`, `host`, `host_id`, `author_id`, `author_name`, `created_at` or `source_url` changed.

#### Scenario: A row lost by the rewrite

- **WHEN** `REV` holds `claude:r1-m4` and the working file does not
- **THEN** the check reports one missing row of the collection, names `claude:r1-m4` when given `--show-ids`, and exits 1

#### Scenario: A changed id

- **WHEN** a row's id is `claude:r1-m4` at `REV` and `claude:m4` now
- **THEN** the check reports one row missing and one row added

#### Scenario: A tombstone lost by the rewrite

- **WHEN** `REV` holds a tombstone for `claude:r1-m2`, the working file holds neither it nor the row, and `--allow-removal` is given
- **THEN** the check still reports the missing tombstone and exits 1

### Requirement: A migration loses a field's values only by name

The migration check SHALL report each field that held a value in a collection at `REV` and holds none in that collection now, unless `--retire COLLECTION.FIELD` names it, and SHALL print, for each retired field, how many rows held a value.

#### Scenario: A renamed field

- **WHEN** every `note` at `REV` is under `comment` now and `--retire recipes.note` is given
- **THEN** the check passes and prints the number of rows that held `note`

#### Scenario: A field dropped without being named

- **WHEN** `source` held a value in 9 rows at `REV`, no row holds it now, and no `--retire` names it
- **THEN** the check reports `recipes.source` with the count 9 and exits 1

### Requirement: A row from another schema is left whole

`pull` SHALL treat a pulled row whose `schema` differs from the manifest's, lower or higher, as written for another shape: it SHALL leave an `append` row git already holds unchanged, SHALL skip any other such row and count it under its schema number, and in a `state` collection SHALL keep git's row for that id. It SHALL drop no field from such a row, and SHALL read a row without `schema` as schema 1.

#### Scenario: A state row the host holds in the old shape

- **WHEN** the manifest is at schema 2, git holds the migrated `claude:r1-s1`, and a complete read returns `r1-s1` with `schema` 1
- **THEN** git's row is unchanged and `pull` counts one row skipped for schema 1

#### Scenario: A new row written by the old page

- **WHEN** the manifest is at schema 2 and a pull returns a row git lacks with `schema` 1
- **THEN** the row is not written, `pull` counts it, and no other row changes

#### Scenario: A row with no schema

- **WHEN** the manifest is at schema 2 and a pulled row has no `schema`
- **THEN** `pull` treats it as schema 1

#### Scenario: A row from a newer page at schema 1

- **WHEN** the manifest has no `schema` and a pulled row says `schema` 2
- **THEN** the row is not written and `pull` counts one row skipped for schema 2

#### Scenario: A row that claims the current schema

- **WHEN** a pulled row says `schema` 2 and holds a field the manifest does not declare
- **THEN** the row is checked as every row is: the undeclared field is not stored

### Requirement: A skipped row comes in through a rows file

A row that `pull` skipped for its schema SHALL be accepted by `pull --from COPY FILE` when the file holds it in the current shape, and later pulls through the adapter SHALL leave that row unchanged in an `append` collection.

#### Scenario: The owner rewrites one row

- **WHEN** the owner writes the skipped row `r1-m9` into a rows file in the current shape and pulls the file from `claude`
- **THEN** git holds `claude:r1-m9`, and the next pull through the adapter leaves it unchanged

### Requirement: A site above schema 1 needs adapters that report a row's schema

When the manifest's `schema` is above 1, `plan` and `pull` SHALL exit 2, and `check --adapters` SHALL report a problem, for a copy with `write` or `form` access to a collection that reaches git whose adapter's `describe` does not say `row_schema: true`.

#### Scenario: An adapter that cannot say which schema wrote a row

- **WHEN** the manifest is at schema 2 and the `chatgpt` copy's adapter has no `row_schema: true`
- **THEN** `pull --from chatgpt` exits 2 and names the copy

### Requirement: The page stores the schema with each row

A page built with `site/shared/sitesync.js` SHALL store the manifest's `schema` with every row it writes on a host.

#### Scenario: A message written at schema 2

- **WHEN** a reader sends a message on a copy whose build holds a manifest at schema 2
- **THEN** the stored row carries the schema 2
