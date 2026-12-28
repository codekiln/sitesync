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

When an adapter answers with `needs`, the core SHALL refuse any call whose tool is not in that adapter's allowlist, and any write tool outside a `publish` during `apply`. Otherwise it SHALL write a work order, keep the order's hash in the person's order-hash folder, print the calls, and exit 4. `sitesync resume` SHALL refuse a work order that no longer matches its hash, and for a publish SHALL repeat every check `apply` makes before sending the request again with the saved results.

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

### Requirement: A Claude operation's arguments are checked

For a call that names a Claude operation, the core SHALL refuse the call, write no work order and exit 2 unless its `args` holds only `connector` and `builtin`, at least one, each an object, for a tool set the operation has, and unless `builtin` names the operation's action and only keys the operation takes, with an address on `https://claude.ai/artifact/`.

#### Scenario: A read operation that carries a write action

- **WHEN** an adapter answers `status` with a `read_artifact` call whose `builtin` arguments say `"action":"publish"`
- **THEN** the core refuses the call, writes no work order, and exits 2

#### Scenario: An operation with an unknown argument key

- **WHEN** an adapter asks for `list_rows` with `args` `{"connector":{…},"shell":{…}}`, or for `read_artifact_files` with `out_dir`
- **THEN** the core refuses the call and exits 2

#### Scenario: A publish that forces

- **WHEN** an adapter asks for `publish_artifact` with `force` or a file copied from another artifact
- **THEN** the core refuses the call and exits 2

### Requirement: A Claude write operation is always a write

The core SHALL treat `publish_artifact` and `declare_artifact_capabilities` as write operations wherever the adapters file lists them, and SHALL refuse one that the adapters file does not list under `write`.

#### Scenario: A write operation listed as read

- **WHEN** an adapters file lists `publish_artifact` under `read` and an adapter asks for it during `apply`
- **THEN** the core refuses the call and exits 2

### Requirement: Order show names each operation's tools

`sitesync order show` SHALL print, for each call that names a Claude operation, `tools`: its connector tool and its built-in tool and action, with `null` for a set that has none.

#### Scenario: Order show names the tools

- **WHEN** an order holds a `read_artifact` call
- **THEN** `sitesync order show` prints `"tools":{"builtin":{"action":"read","tool":"Artifact"},"connector":"get_artifact"}`

### Requirement: An adapter may ask for the build in status

The core SHALL accept `status_build` in a `describe` answer only as `true` or `false`, and SHALL read a missing key as `false`. To an adapter that says `status_build: true`, every `status` request in `plan` and `apply` SHALL carry `dir`, an absolute path to a folder holding the build the answer is compared with, and `digest`, that build's digest. Other adapters SHALL get `status` requests without either key.

#### Scenario: An adapter that asks for the build

- **WHEN** an adapter's `describe` says `status_build: true` and `plan` asks it for `status`
- **THEN** the request holds `dir`, the absolute path of the copy's build folder, and `digest`, the build digest `plan` compares the answer with

#### Scenario: An adapter that does not ask

- **WHEN** an adapter's `describe` answer has no `status_build` key
- **THEN** its `status` requests hold neither `dir` nor `digest`

#### Scenario: A describe answer with a malformed status_build

- **WHEN** an adapter answers `describe` with `"status_build":"yes"`
- **THEN** the core refuses the answer, publishes nothing, and exits 2

### Requirement: Describe may report a host's size limits

The core SHALL accept, in a `describe` answer's `limits` object, only the keys `bytes`, `files`, `file_bytes` and `types`. `bytes`, `files` and `file_bytes` SHALL each be a positive integer: the most bytes in one copy, the most files in one copy, and the most bytes in one file. A missing key SHALL mean the adapter reports no limit of that kind. The core SHALL refuse any other key or value, publish nothing and exit 2.

#### Scenario: An adapter that reports its host's limits

- **WHEN** an adapter answers `describe` with `"limits":{"files":511,"file_bytes":23000000}`
- **THEN** the core accepts the answer and checks each build of that adapter's copies against those limits

#### Scenario: An adapter that predates these keys

- **WHEN** an adapter's `describe` answer holds `limits` with only `bytes`
- **THEN** the core checks only the copy's total bytes

### Requirement: Describe may report the file types a host serves

`limits.types` SHALL be a list of at most 200 distinct file extensions, each 1 to 16 lowercase ASCII letters or digits with no dot, or the empty string for a file with no extension. The core SHALL refuse any other list, publish nothing and exit 2.

#### Scenario: A malformed type list

- **WHEN** an adapter's `limits.types` holds `".html"`, `"HTML"`, a repeated name, or more than 200 names
- **THEN** the core refuses the answer, publishes nothing, and exits 2

### Requirement: Describe may report how a host finds a path

The core SHALL accept a `paths` key in a `describe` answer only as `"exact"`, when the host serves a file only at its own path, or `"pretty"`, when it also serves `x.html` for `x` and `x/index.html` for `x` and `x/`. It SHALL read a missing `paths` as `"pretty"`, and refuse any other value, publish nothing and exit 2.

#### Scenario: An unknown paths value

- **WHEN** an adapter answers `describe` with `"paths":"folders"`
- **THEN** the core refuses the answer, publishes nothing, and exits 2

#### Scenario: An adapter without paths

- **WHEN** an adapter's `describe` answer has no `paths` key
- **THEN** the core checks no link in that adapter's copies

### Requirement: A work order names its adapters file

A work order that the core writes SHALL record the absolute path of the adapters file the command loaded, inside the part of the order its hash covers. An order the live harness writes for its own calls SHALL record none. `sitesync order show` SHALL print the order's adapters file. The core SHALL refuse an order written in an earlier order format and say to run the command again.

#### Scenario: An order from an earlier sitesync

- **WHEN** `sitesync resume` reads an order whose format version is 2
- **THEN** it says the order was written by an older sitesync and to run the command that wrote it again, and exits 2

### Requirement: Resume refuses another adapters file

`sitesync resume` and `sitesync-live resume` SHALL refuse, before starting any adapter, an order whose recorded adapters file is not the one the resuming command was given, and SHALL never load an adapters file because an order names it. When `sitesync` stops for an agent, its last line SHALL name the order's folder and the adapters file.

#### Scenario: Resume with the file the order was written with

- **WHEN** `sitesync plan site --adapters /home/sam/test/adapters.json` stops with exit 4 and prints `{"order":"…/work/3f2a…","adapters":"/home/sam/test/adapters.json"}`, and the agent's shell sets `XDG_CONFIG_HOME` to `/home/sam/.config`
- **THEN** `sitesync resume ORDER --adapters /home/sam/test/adapters.json` continues the plan with the programs and tool lists in `/home/sam/test/adapters.json`

#### Scenario: Resume with the default file when the order names another

- **WHEN** the order records `/home/sam/test/adapters.json` and `sitesync resume ORDER` runs with no `--adapters`, so the default file is `/home/sam/.config/sitesync/adapters.json`
- **THEN** `resume` names both files, starts no adapter, and exits 2

#### Scenario: A forged order names another adapters file

- **WHEN** a repository holds an order and a matching hash in its `.sitesync` folder, and the order names an adapters file outside the working tree that the person never gave sitesync
- **THEN** `sitesync resume ORDER` with the person's own adapters file refuses the order, starts no program from either file, and exits 2

#### Scenario: The live harness resumes with another file

- **WHEN** `sitesync-live resume ORDER` continues a `live:test` run whose adapters file is not the one the order records
- **THEN** it refuses the order before starting an adapter and reports the run stopped, naming both files

### Requirement: A work order's hash lives outside the repository

The core SHALL keep each work order's hash in `<orders>/<id>`: `$XDG_STATE_HOME/sitesync/orders` for an absolute `XDG_STATE_HOME`, else `$HOME/.local/state/sitesync/orders`. Only the environment SHALL choose `<orders>`, never a flag or the exit-4 line. `order show`, `result` and `resume` SHALL accept an order only when its hash in `<orders>` matches, and a refusal for a missing hash SHALL name the folder looked in.

#### Scenario: A forged order with its hash committed in the site folder

- **WHEN** a repository holds `site/.sitesync/work/<id>/order.json` and a matching `site/.sitesync/orders/<id>`, and the person's `<orders>` folder holds no `<id>`
- **THEN** `sitesync order show` and `sitesync resume` refuse the order, print no tool call, start no adapter, name the `<orders>` folder they looked in, and exit 2

#### Scenario: An order from an older sitesync

- **WHEN** `sitesync resume` reads an order an older sitesync wrote, whose hash is in `<state>/orders/<id>` only
- **THEN** it says no hash is kept for the order in `<orders>`, that an older sitesync may have written it, and to run the command again, and exits 2

#### Scenario: An agent's shell sets another state home

- **WHEN** `sitesync plan` stops with exit 4, and the agent's shell runs `sitesync order show ORDER` with another `XDG_STATE_HOME`
- **THEN** `order show` refuses the order and names the folder it looked in, so the agent can show the person why it stopped

### Requirement: The order-hash folder is the person's own

When writing or reading a work order, the core SHALL refuse an `<orders>` folder or hash file that lies inside the site's working tree or the order's state folder, passes through a symbolic link, or that a user other than its owner can write.

#### Scenario: The order-hash folder lies inside the checkout

- **WHEN** `XDG_STATE_HOME` names a folder inside the site's working tree, and that folder holds a matching hash for an order in the repository
- **THEN** `sitesync order show` refuses the order because the hash folder lies inside the working tree, and exits 2

### Requirement: A pulled row may say which schema wrote it

The `describe` answer SHALL accept an optional boolean `row_schema`, false when absent. A pull row SHALL accept an optional `schema`, a positive integer, only from an adapter that says `row_schema: true`; the core SHALL refuse the answer of any other adapter that sends it, and a `schema` that is not a positive integer.

#### Scenario: A row with its schema

- **WHEN** an adapter that says `row_schema: true` answers `{"row":{"id":"r1-m1","schema":2,"fields":{…}}}`
- **THEN** the core reads the row as written under schema 2

#### Scenario: A schema that is not a number

- **WHEN** a pull row holds `"schema": "2"`
- **THEN** the core refuses the answer and exits 2

#### Scenario: An adapter that did not describe row schemas

- **WHEN** an adapter without `row_schema: true` sends a row with `schema`
- **THEN** the core refuses the answer and exits 2

### Requirement: A restore carries the schema to an adapter that reports it

A `restore` request SHALL carry `schema`, the manifest's schema number, when the adapter's `describe` says `row_schema: true`, and SHALL carry no `schema` otherwise.

#### Scenario: A restore at schema 2

- **WHEN** the manifest is at schema 2 and `apply` sends a restore to an adapter that says `row_schema: true`
- **THEN** the request holds `"schema": 2`
