# data-repository Specification

## Purpose

Keep a site's rows in a repository of their own, apart from the site's code, so the rows can be private, reviewed and backed up on their own, and reach a terminal, a log or a published build only when the owner asks.

## Requirements

### Requirement: The manifest holds an opaque data id

The manifest SHALL accept an optional top-level `data` object with exactly one key, `id`, of 16 to 64 lowercase letters and digits. The parser SHALL refuse any other key under `data` and an id outside that form. The core SHALL build no path and no address from the id.

#### Scenario: A declared id

- **WHEN** a manifest holds `"data": {"id": "k7q2m9x4c1v8b3n6"}`
- **THEN** `check` accepts the manifest

#### Scenario: An id that names a repository

- **WHEN** a manifest holds `"data": {"id": "example/recipes-data"}`
- **THEN** `check` refuses the manifest and names the key

#### Scenario: A repository address under data

- **WHEN** a manifest holds `"data": {"id": "k7q2m9x4c1v8b3n6", "url": "https://example.test/recipes-data.git"}`
- **THEN** `check` refuses the manifest and names the unknown key `url`

### Requirement: The person gives the data root

For a site with `data`, every command that reads or writes rows SHALL take the data root from `--data DIR` and from nowhere else. The core SHALL refuse a `DIR` that is relative, passes through a symbolic link, lies outside a git working tree, lies inside the site's git working tree, or that a user other than its owner can write. It SHALL refuse `--data` for a site without `data`.

#### Scenario: No data root given

- **WHEN** a site has `data` and `sitesync pull --from claude` runs without `--data`
- **THEN** `pull` exits 2, starts no adapter, and says to give `--data`

#### Scenario: A data root inside the app checkout

- **WHEN** `--data` names a folder inside the site's git working tree
- **THEN** the command exits 2 and reads no row

#### Scenario: A data root behind a symbolic link

- **WHEN** a folder on the way to `--data DIR` is a symbolic link
- **THEN** the command exits 2 and reads no row

#### Scenario: A file in the repository names a data folder

- **WHEN** a file in the site's repository names a folder for the site's rows
- **THEN** the core ignores it and uses only `--data`

### Requirement: A data root carries the site's id

A data root SHALL hold `sitesync-data.json`, a regular file beside the `data/` folder, with exactly the keys `v`, `id` and `schema`. The core SHALL refuse a data root whose file is missing, is a symbolic link, holds another key, or whose `id` differs from the manifest's, before it reads or writes a row.

#### Scenario: Another site's data root

- **WHEN** the manifest's id is `k7q2m9x4c1v8b3n6` and `DIR/sitesync-data.json` holds the id `p4w8z1r6t3y9u2e5`
- **THEN** the command exits 2, names both ids, and reads no row

#### Scenario: An extra key

- **WHEN** `DIR/sitesync-data.json` holds a `token` key
- **THEN** the command exits 2 and names the key

### Requirement: Rows live only in the data root

For a site with `data`, the core SHALL read and write rows only in `DIR/data/`, and `check` SHALL report a `data/` folder in the site folder.

#### Scenario: Rows left beside the code

- **WHEN** a site has `data` and `SITE/data/recipes.jsonl` exists
- **THEN** `check` reports the file and exits 1

#### Scenario: A pull changes only the data checkout

- **WHEN** `pull --from claude --data DIR` adds a row
- **THEN** `DIR/data/recipes.jsonl` gains one line and no file in the site's working tree changes

### Requirement: Moving rows changes no row

Rows files moved unchanged from a site folder to a data root SHALL pass `check`, and a `pull` that finds no new row afterwards SHALL change no file.

#### Scenario: Rows moved to a data root

- **WHEN** `data/recipes.jsonl` is moved unchanged into a data root and the manifest gains `data`
- **THEN** `check --data DIR` passes, every row has the id it had, and a `pull` of the same host rows writes nothing

### Requirement: A site with data keeps its working files in a state folder

For a site with `data`, `pull`, `plan`, `apply`, `export`, `backup` and the `media` commands SHALL refuse to run without `--state`, and the core SHALL refuse a state folder inside the data checkout as it refuses one inside the site's working tree.

#### Scenario: A pull without a state folder

- **WHEN** a site has `data` and `pull` runs with `--data` and without `--state`
- **THEN** `pull` exits 2 and writes no work order

#### Scenario: A state folder inside the data checkout

- **WHEN** `--state` names a folder inside the data checkout
- **THEN** the command exits 2

### Requirement: Private rows are reported as counts

For a site with `data`, `check`, `pull`, `plan`, `apply` and `resume` SHALL print, for each collection, only counts of rows and the rule or step each count is for. They SHALL print a row's id only when given `--show-ids`, a row's content only when given `--show-rows`, and a field value, author name or author id in no other case.

#### Scenario: A skipped row

- **WHEN** a pulled row's `note` is longer than its field's `max`
- **THEN** `pull` prints that one row of the collection was skipped because `note` is longer than `max`, and prints neither the row's id nor its text

#### Scenario: A row id a reader chose

- **WHEN** a pulled row's host id is text a reader typed, and the row is skipped
- **THEN** the output does not hold that text

#### Scenario: A restore plan in a log

- **WHEN** `plan --restore claude --data DIR` plans 12 rows with no other flag
- **THEN** the output says 12 rows of `messages` and holds no id, field value or author

#### Scenario: A person asks for ids

- **WHEN** the same plan runs with `--show-ids`
- **THEN** the output also holds the 12 ids and no field value

#### Scenario: A person asks for the rows

- **WHEN** the same plan runs with `--show-rows`
- **THEN** the output holds each row as the plan file holds it

### Requirement: Program text is saved, not printed

For a site with `data`, the core SHALL print no text an adapter or a store program wrote, neither its standard error nor the `error` of an answer. It SHALL print the program's role, the request and how it failed, SHALL save the text in a file under the state folder, and SHALL print that file's path.

#### Scenario: An adapter that fails with a row in its error

- **WHEN** an adapter answers `{"ok":false,"error":"bad row: …"}` holding a row's text
- **THEN** the output names the copy, the request and the saved file, and holds none of the error text

#### Scenario: A store program that writes to standard error

- **WHEN** a store program exits non-zero after writing to standard error
- **THEN** the output holds none of that text, and the file under the state folder holds it

### Requirement: A collection is private unless it says publish

A collection of a site with `data` SHALL accept `publish`, a boolean that is false when absent. The parser SHALL refuse `publish` in a site without `data`.

#### Scenario: A collection with no publish key

- **WHEN** a site has `data` and `notes` has no `publish` key
- **THEN** `sitesync export` writes no rows file for `notes`

#### Scenario: Publish without a data repository

- **WHEN** a site without `data` declares `"publish": true` on a collection
- **THEN** `check` refuses the manifest

### Requirement: The export holds only what is published

`sitesync export` SHALL write `<state>/export/` holding, for each collection with `publish: true`, its rows file without tombstones, and under `files/` each upload those rows name, taken from the verified media folder. It SHALL write no row and no upload of any other collection, SHALL replace what an earlier export left, and SHALL exit 1, naming the file, when an upload is missing from the verified media folder.

#### Scenario: One published and one private collection

- **WHEN** `recipes` says `publish: true`, `notes` does not, and `sitesync export` runs
- **THEN** the export holds `data/recipes.jsonl` and the photos its rows name, and nothing of `notes`

#### Scenario: A photo only a private row names

- **WHEN** only a row of `notes` names `aaaa…0001.png`
- **THEN** the export's `files/` folder does not hold it

#### Scenario: A collection made private again

- **WHEN** `recipes` loses `publish: true` and `sitesync export` runs again
- **THEN** the export no longer holds `data/recipes.jsonl`

### Requirement: Plan refuses an export from other rows

For a site with `data`, `plan` SHALL compute the export from the data checkout's commit and SHALL refuse, with exit 2, when `<state>/export/` is missing or differs from it.

#### Scenario: Rows changed after the export

- **WHEN** a commit adds a row to `recipes` after `sitesync export` ran
- **THEN** `plan` exits 2 and says to run `sitesync export` and build again

### Requirement: The reference build reads only the export

For a site with `data`, `mise run site:build` SHALL read rows and uploads only from the export folder, and SHALL fail when it is given no export folder.

#### Scenario: A build with the data root present

- **WHEN** the demo build runs for a site with `data` while the data root holds a private collection
- **THEN** no file in `dist/` holds a row or an upload of that collection

### Requirement: A tombstone marks a row the owner removed

A rows file SHALL accept a line holding exactly `id`, `host`, `host_id` and `"removed": true`. `check` SHALL accept it, and SHALL report a tombstone with any other key and a tombstone whose id a row in the file also has. In a collection that declares a field named `removed`, no line SHALL be a tombstone: `"removed": true` is that field's value.

#### Scenario: A removed message

- **WHEN** `data/messages.jsonl` holds `{"host":"claude","host_id":"r1-m2","id":"claude:r1-m2","removed":true}`
- **THEN** `check` accepts the file

#### Scenario: A collection with a field named removed

- **WHEN** a collection declares a `bool` field `removed`, and its rows file holds rows with `"removed": true` and `"removed": false`
- **THEN** `check` accepts both as rows, and `pull` changes either row when the host changes its value

#### Scenario: A tombstone and a row with one id

- **WHEN** a rows file holds a tombstone and a row that both have the id `claude:r1-m2`
- **THEN** `check` reports one id held by both a tombstone and a row, and exits 1

### Requirement: A tombstoned row never comes back

`pull`, through an adapter or from a rows file, SHALL never add or replace a row whose id has a tombstone, SHALL keep the tombstone, and SHALL say how many rows it left out. `plan --restore` SHALL plan no tombstoned row and SHALL treat a host row with a tombstone as a row git holds.

#### Scenario: The host still holds a removed row

- **WHEN** git holds a tombstone for `claude:r1-m2` and a pull from `claude` returns `r1-m2`
- **THEN** the rows file is unchanged and `pull` says it left out one removed row

#### Scenario: A complete state read without the row

- **WHEN** a complete read of a `state` collection no longer holds a tombstoned row
- **THEN** the tombstone stays in the rows file

#### Scenario: A rows file that holds a removed row

- **WHEN** `pull --from claude rows.json` runs and the file holds a row whose id has a tombstone
- **THEN** the row is not written and the tombstone stays

#### Scenario: A restore after a removal

- **WHEN** git holds 3 `messages` rows from `claude` and a tombstone for a fourth, and the host holds none
- **THEN** the restore plan holds the 3 rows and not the fourth

### Requirement: A read that is not complete removes nothing

`pull` SHALL remove a row from git only when a complete read of a `state` collection no longer holds it. A row absent from an incomplete read, or from an `append` read, SHALL stay.

#### Scenario: A paged read that stopped early

- **WHEN** a `state` collection's read ends with `complete: false` and lacks a row git holds
- **THEN** the row stays in git

### Requirement: Pull stops when the data checkout changes under it

`pull` SHALL refuse to start when a rows file it would write has uncommitted changes, unless given `--allow-dirty`. Before it writes, it SHALL check that the data checkout's branch and commit are those it started with and that every rows file it replaces is as it read it, and SHALL otherwise exit 2 and write nothing.

#### Scenario: Two pulls at once

- **WHEN** a second process rewrites `data/recipes.jsonl` after `pull` read it and before `pull` writes
- **THEN** `pull` exits 2, names the rows file, and writes nothing

#### Scenario: The branch changed during the pull

- **WHEN** the data checkout is switched to another branch while `pull` waits for its adapter
- **THEN** `pull` exits 2 and writes nothing

#### Scenario: Uncommitted rows

- **WHEN** `data/recipes.jsonl` has uncommitted changes and `pull` runs without `--allow-dirty`
- **THEN** `pull` exits 2 before it starts an adapter

### Requirement: A plan names both commits

For a site with `data`, `plan` SHALL record the data checkout's `HEAD` commit beside the site's commit, and SHALL refuse a data checkout that is off its default branch or has uncommitted changes.

#### Scenario: A plan for a site with data

- **WHEN** `plan --data DIR` runs with the data checkout clean on its default branch
- **THEN** the plan file holds the site's commit and `data_commit`

#### Scenario: A plan from a pull branch

- **WHEN** `plan --data DIR` runs while the data checkout is on a branch other than its default branch
- **THEN** `plan` exits 2

### Requirement: A work order names both checkouts

A work order of a site with `data` SHALL record the data root, the data checkout's branch and commit, and the site's commit. `resume` SHALL need no `--data` flag, and SHALL refuse the order, with exit 2, when any of them changed or the data checkout has uncommitted changes the command did not make.

#### Scenario: Resuming a pull

- **WHEN** a pull stopped for an agent, the results are saved, and `sitesync resume ORDER` runs with both checkouts as they were
- **THEN** the pull continues and writes its rows into the recorded data root

#### Scenario: The data checkout moved before resume

- **WHEN** a commit lands in the data checkout after the order was written
- **THEN** `resume` refuses the order and exits 2

#### Scenario: The app checkout moved before resume

- **WHEN** the site's checkout is at another commit than the order recorded
- **THEN** `resume` refuses the order and exits 2
