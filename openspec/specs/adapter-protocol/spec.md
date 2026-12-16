# adapter-protocol Specification

## Purpose

The core talks to each host only through a host adapter, a separate program chosen by the user, so that host details and credentials stay out of the core and a hostile or broken adapter can affect only its own copy.

## Requirements

### Requirement: The user's configuration chooses the adapter

The core SHALL start a copy's adapter only from the program path the user's adapters file gives for that copy, SHALL refuse an adapters file or program inside the working tree, behind a symbolic link, or writable by another user, and SHALL start the program with no shell, no arguments, and an environment holding exactly the names and values that entry gives.

#### Scenario: A manifest cannot choose a program

- **WHEN** a site's manifest or any file in the repository names a program for a copy
- **THEN** the core ignores it and uses only the adapters file

#### Scenario: Environment is cleared

- **WHEN** an adapter entry gives `{"PATH": "/usr/bin"}` and the user's shell has `GH_TOKEN` set
- **THEN** the adapter sees `PATH=/usr/bin` and does not see `GH_TOKEN`

#### Scenario: Adapters file in the repository

- **WHEN** `--adapters` names a file inside the working tree
- **THEN** the core refuses it and exits 2

### Requirement: Strict answers

The core SHALL refuse an adapter answer that is not one JSON object per line, has a key the protocol does not define, is longer than 16 MiB, nests deeper than 32, does not end with exactly one `ok` line, has output after that line, or comes from an adapter that exits non-zero, and SHALL stop an adapter that runs past its time limit.

#### Scenario: Unknown key in an answer

- **WHEN** a `publish` answer holds `{"ok":true,"address":"https://example.test","host_id":"a1","token":"x"}`
- **THEN** the core reports the unknown key `token`, writes no record, and exits 2

#### Scenario: Adapter never answers

- **WHEN** an adapter reads its request and then waits forever
- **THEN** the core stops it after the time limit and exits 2

### Requirement: Rows from an adapter keep their own origin

The core SHALL stamp every row an adapter returns with the copy the adapter serves, whatever the row claims, and SHALL check each row against the manifest before merging it.

#### Scenario: A row claims another host

- **WHEN** the `chatgpt` adapter returns a row whose id is `claude:42`
- **THEN** the row is stored with host `chatgpt` and id `chatgpt:claude:42`, or refused if that id breaks the id pattern

### Requirement: Agent step

When an adapter answers with `needs`, the core SHALL refuse any call whose tool is not in that adapter's allowlist, and any write tool outside a `publish` during `apply`. Otherwise it SHALL write a work order, keep the order's hash outside the order's folder, print the calls, and exit 4. `sitesync resume` SHALL refuse a work order that no longer matches its hash, and for a publish SHALL repeat every check `apply` makes before sending the request again with the saved results.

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

### Requirement: A tool is either read or write

The core SHALL refuse an adapters file in which an adapter's `tools` lists the same tool under both `read` and `write`.

#### Scenario: A write tool also listed as a read tool

- **WHEN** an adapter's `tools` is `{"read": ["get_artifact", "publish_files"], "write": ["publish_files"]}`
- **THEN** the core refuses the adapters file, names `publish_files`, starts no adapter, and exits 2

### Requirement: An adapter may check the plan's from itself

The core SHALL accept `checks_from` in a `describe` answer only as `true` or `false`, and SHALL read a missing key as `false`. An adapter that says `checks_from: true` SHALL, in `publish`, read the copy before its first write, answer `ok:false` with no write when the copy shows neither `from` nor `digest`, write nothing when the copy already shows `digest`, and, when `record` is null, find an earlier copy the way `status` does and never create a second one.

#### Scenario: A describe answer with a malformed checks_from

- **WHEN** an adapter answers `describe` with `"checks_from":"yes"`
- **THEN** the core refuses the answer, publishes nothing, and exits 2

#### Scenario: An adapter that predates checks_from

- **WHEN** an adapter's `describe` answer has no `checks_from` key
- **THEN** the core treats the adapter as one that does not check `from`
