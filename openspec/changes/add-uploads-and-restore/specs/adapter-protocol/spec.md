## ADDED Requirements

### Requirement: describe says whether a host serves files and restore

The `describe` answer SHALL accept optional boolean keys `files` and `restore`, each false when absent. When a copy has `write` access to a collection with an `image` field and its adapter does not set `files`, `check --adapters` SHALL report a problem and exit 1, as it does for every other difference between the manifest and an adapter, and `plan` and `pull` SHALL exit 2. The core SHALL send a `restore` request only to an adapter that sets `restore`.

#### Scenario: An image collection on a copy whose adapter cannot read files

- **WHEN** `photos` has an `image` field, the `chatgpt` copy's access is `write`, and the ChatGPT adapter's `describe` has no `files: true`
- **THEN** `plan` and `pull --from chatgpt` exit 2 and say to give that copy `link` or `none`, and `check --adapters` reports the same problem and exits 1

### Requirement: A pull request names the image fields

A `pull` request for a collection with `image` fields SHALL carry `images`, an object of each field's name and `max_bytes`, and, for an `append` collection, `have`, the host ids of that copy's rows git already holds.

#### Scenario: Rows git already holds

- **WHEN** git holds `claude` rows `r1-p1` and `r1-p2` of the append collection `photos`
- **THEN** the pull request's `have` holds `r1-p1` and `r1-p2`, and the adapter may send those rows without their files

### Requirement: File lines in a pull answer

A `pull` answer SHALL accept lines `{"file":{"ref":…,"sha256":…,"base64":…}}` and `{"skipped":{"id":…,"reason":…}}` beside its row lines, each with exactly those keys. `ref` SHALL match `[A-Za-z0-9._:-]{1,200}`, `sha256` SHALL be 64 lowercase hexadecimal digits of the bytes as sent, and `base64` SHALL use the standard alphabet with padding. The core SHALL refuse bytes that do not match `sha256`, and SHALL never use `ref` or `sha256` to build a path.

#### Scenario: Bytes that do not match their hash

- **WHEN** a file line has a `sha256` that differs from the hash of its decoded `base64`
- **THEN** the core refuses the pull, changes no file, and exits 2

#### Scenario: A ref shaped like a path

- **WHEN** a file line's `ref` is `../../.git/config`
- **THEN** the core refuses the pull and writes nothing

### Requirement: A pull's files are bounded

The core SHALL refuse a pull that gives one `ref` twice with different bytes, or adds more than 64 MiB or more than 200 new files, unless given `--allow-large-files`. It SHALL ignore and count a file line no accepted row names.

#### Scenario: One ref with two different files

- **WHEN** the first page of a pull carries `ref` `asset-9` with one image and the second page carries `asset-9` with another
- **THEN** the core refuses the pull and writes nothing

#### Scenario: A host that floods a pull with images

- **WHEN** the adapter sends 300 new files in one pull and `--allow-large-files` is not given
- **THEN** the core refuses the pull and writes nothing

#### Scenario: A file no row names

- **WHEN** a pull carries a file line whose `ref` no accepted row names
- **THEN** the core writes no file for it and says how many it ignored

### Requirement: The list read for a restore plan

For `plan --restore` and for `apply`'s reads around a restore, the core SHALL send a `pull` request with `"lists": true` and no `have`, only to an adapter whose `describe` sets `restore`. The answer SHALL carry no file or skipped lines, SHALL hold the host's own value in each `image` field, SHALL carry one line `{"list":{"author":…}}` for every reader whose list of the collection exists on the host, empty or not, and its last page SHALL say `"lists": true`.

#### Scenario: A reader who emptied their list

- **WHEN** the host's `readers/r1` holds an empty `messages` list and git holds `claude:r1-m1`
- **THEN** the answer carries `{"list":{"author":"r1"}}` and no row of `r1`, and the plan holds no row of `r1`

### Requirement: A list read is refused or incomplete when it cannot be trusted

The core SHALL refuse a list read's answer when a `list` line repeats an author, when a `list` line or `"lists": true` answers a request without `lists`, when the last page lacks `"lists": true`, or when a file or skipped line appears. It SHALL treat the read as incomplete when a page says `complete: false`, a row's author has no `list` line, or a row fails the merge's field checks.

#### Scenario: An adapter that ignores the list key

- **WHEN** the core sends `"lists": true` and the last page has no `"lists": true`
- **THEN** the core refuses the answer, plans no restore, and exits 2

#### Scenario: A row whose reader has no list line

- **WHEN** the answer holds a row of author `r2` and no `{"list":{"author":"r2"}}`
- **THEN** the plan holds no step for that collection and says the read is incomplete

### Requirement: The restore request

The core SHALL send `{"op":"restore","v":…,"site":…,"copy":…,"record":…,"collection":…,"key":…,"rows":[…]}`, where `key` is the SHA-256 of the step as the plan file holds it, and SHALL accept only `{"ok":true,"restored":N}` where N equals the number of rows sent, `ok:false`, or `needs`.

#### Scenario: An adapter restores fewer rows than sent

- **WHEN** the core sends 12 rows and the adapter answers `{"ok":true,"restored":11}`
- **THEN** `apply` reports the restore as incomplete and exits 2

### Requirement: Write tools per operation

The adapters file SHALL accept, beside `tools.read` and `tools.write`, a list `tools.restore`. The core SHALL refuse a call to a tool from `tools.write` outside a `publish`, a tool from `tools.restore` outside a `restore`, and an adapters file that lists one tool in two of the three lists.

#### Scenario: A publish asks for a restore tool

- **WHEN** the Claude adapter's `tools.restore` lists `db_write` and its answer to `publish` asks for `db_write`
- **THEN** the core refuses the call and exits 2

### Requirement: Resume after a saved write

For a publish or a restore, `sitesync resume` SHALL repeat every check `apply` makes before an order that asks for a write tool. After a write's result is saved, it SHALL check only the order's hash and the checkout before sending the request again with the saved results.

#### Scenario: Resuming a restore after its write

- **WHEN** the agent saved the result of a restore's `db_write` and runs `sitesync resume`
- **THEN** the core checks the order's hash and the checkout, sends the result to the adapter, and then reads the host to verify the restore, without repeating the check that the host is unchanged since the plan

## MODIFIED Requirements

### Requirement: Agent step

When an adapter answers with `needs`, the core SHALL refuse any call whose tool is not in that adapter's allowlist, and any write tool outside a `publish` or `restore` during `apply`. Otherwise it SHALL write a work order, keep the order's hash outside the order's folder, print the calls, and exit 4. `sitesync resume` SHALL refuse a work order that no longer matches its hash.

#### Scenario: An agent finishes a publish

- **WHEN** an adapter answers `publish` with `{"ok":true,"needs":[{"tool":"publish_files","args":{…}}]}`, and an agent makes that call and saves its result in the work order
- **THEN** `sitesync resume` sends the result to the adapter, receives the address and host id, and writes the copy's record

#### Scenario: A changed work order

- **WHEN** a work order's calls are edited after the core wrote it
- **THEN** `sitesync resume` refuses it and exits 2

#### Scenario: A status round asks for a write tool

- **WHEN** an adapter answers `status` with a call to `publish_files`
- **THEN** the core refuses the call, writes no work order, and exits 2

#### Scenario: A tool outside the allowlist

- **WHEN** an adapter's `tools` lists `get_artifact` and `db_list`, and its answer asks for `send_message`
- **THEN** the core refuses the call and exits 2

#### Scenario: A pull asks for a write tool

- **WHEN** an adapter answers `pull` with a call to `db_write`
- **THEN** the core refuses the call, writes no work order, and exits 2
