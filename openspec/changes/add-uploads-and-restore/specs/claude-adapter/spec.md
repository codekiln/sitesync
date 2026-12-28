## ADDED Requirements

### Requirement: Uploads are read as assets

For a pull request with `images`, the adapter SHALL list the artifact's assets with `list_assets`, SHALL read each asset a row points to once, with `read_asset` in parts of at most 4 MiB, SHALL join the parts and check them against the SHA-256 `list_assets` gave, and SHALL send them as a file line whose `ref` is the asset's id. It SHALL read no asset for a row in `have` or a value that is already a file name.

#### Scenario: Two rows point to one asset

- **WHEN** two rows' `photo` values are both `asset-9`
- **THEN** the adapter reads `asset-9` once and sends one file line

### Requirement: A bad upload skips its row, not the read

The adapter SHALL answer a `skipped` line, and keep the read complete, for a row whose asset is missing, not readable, larger than the field's `max_bytes` by `list_assets` or by the bytes read, sends parts past its listed size, or whose joined parts do not match the listed hash. A row whose bytes are not an accepted type is skipped by `pull`'s own checks, since a request's `images` does not say which fields are `image` and which are `file`.

#### Scenario: An asset larger than the field allows

- **WHEN** a row points to an asset that `list_assets` gives as 3 MiB and the field's `max_bytes` is 2 MiB
- **THEN** the adapter asks for no `read_asset` for it, answers a `skipped` line for the row, and the page can still say `complete: true`

#### Scenario: Parts that do not join to the listed hash

- **WHEN** the joined parts of an asset hash to a value other than the one `list_assets` gave
- **THEN** the adapter answers a `skipped` line for the row

#### Scenario: An asset that keeps sending parts

- **WHEN** `list_assets` gives an asset as 1 MiB and `read_asset` keeps returning a next offset past 2 MiB
- **THEN** the adapter stops reading it and answers a `skipped` line for the row

### Requirement: One request reads a bounded set of uploads

One request SHALL read at most 20 assets and 24 MiB of listed bytes, within the request's agent rounds, and SHALL answer a `skipped` line that says to pull again for a row whose asset does not fit.

#### Scenario: More uploads than one request reads

- **WHEN** one page's rows point to 21 assets that each fit their field
- **THEN** the adapter reads 20 of them and answers a `skipped` line for the rows of the 21st, saying to pull again

### Requirement: Restore checks each row's reader

`restore` SHALL answer `ok:false`, and ask for no `db_write`, when a row's author id is missing or breaks the author-id rule, or its host id is not its author id, `-` and a row id.

#### Scenario: A row whose host id names another reader

- **WHEN** a row to restore has author id `r1` and host id `r2-m4`
- **THEN** the adapter answers `ok:false` and asks for no `db_write`

### Requirement: The list read reports every reader document holding the collection

For a `pull` request with `"lists": true`, the adapter SHALL read the documents with `db_list` only, call no asset tool, answer a `list` line for every `readers/<author id>` document that holds the collection's field, including an empty list, put each `image` value as the document holds it, and say `"lists": true` on the last page.

#### Scenario: An empty list

- **WHEN** `readers/r1` holds `"messages": []`
- **THEN** the answer carries `{"list":{"author":"r1"}}` and no row of `r1`

### Requirement: Restore writes only the collection's list in each reader's document

`restore` SHALL read the documents with `db_list`, and for each reader SHALL write only the field named for the collection in `readers/<author id>` with a `merge` operation, holding only the restored rows with their row ids, times and fields. It SHALL give `ifVersion` from the read for a document that exists and none for one that does not. It SHALL answer `ok:false`, and ask for no `db_write`, when the read shows a reader's document already holds the collection's field.

#### Scenario: A reader's document also holds another collection

- **WHEN** `readers/r1` holds `messages` and `presence`, and `messages` is restored
- **THEN** the write changes only `messages`

#### Scenario: A reader's list already exists

- **WHEN** a row to restore belongs to `r1`, and the read shows `readers/r1` holds a `messages` field
- **THEN** the adapter answers `ok:false` and asks for no `db_write`

#### Scenario: A document created between read and write

- **WHEN** `readers/r9` did not exist at the read and a reader created it before the write
- **THEN** `db_write` refuses the whole call, the adapter answers `ok:false`, and `apply` writes nothing more

### Requirement: Restore writes in bounded batches

The adapter SHALL write at most 50 documents in one `db_write` call, in the order of their paths, with an idempotency key built from the request's `key`, the collection, the batch number and the versions read for that batch. It SHALL ask for each batch's `db_write` in a round of its own, after the `db_list` round.

#### Scenario: Fifty-one readers

- **WHEN** a restore covers 51 reader documents
- **THEN** the adapter asks for two `db_write` calls, of 50 and 1 documents, with different idempotency keys

### Requirement: The adapter describes files and restore

The adapter SHALL answer `describe` with `files: true` and `restore: true`, SHALL add `list_assets` and `read_asset` to its read tools and `db_write` to its restore tools, and SHALL name the record's artifact in every call.

#### Scenario: A pull never writes

- **WHEN** the adapter answers any `pull` request
- **THEN** no call in its answer is `db_write`
