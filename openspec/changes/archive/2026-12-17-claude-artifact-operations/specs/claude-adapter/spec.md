# Spec Delta

## MODIFIED Requirements

### Requirement: Every host operation goes through the agent step

The adapter SHALL answer `describe` with `agent: true` and access `write`, SHALL open no network connection and start no program, and SHALL answer `status`, `publish` and `pull` with operation calls for an agent or, once every result it asked for is saved, with the protocol answer. Its write operations SHALL be `publish_artifact` and `declare_artifact_capabilities`, and every other operation it asks for a read.

#### Scenario: Plan stops for the agent

- **WHEN** `sitesync plan --copy claude` runs for a site whose record names an artifact
- **THEN** the adapter asks for `read_artifact` and `list_artifact_files`, each with the slug under `connector` and the address under `builtin`, and sitesync exits 4 with a work order

#### Scenario: A round that is not the one the adapter asked for

- **WHEN** a request carries a round whose calls differ from the calls the adapter would ask for at that point
- **THEN** the adapter answers `ok:false` and asks for nothing

### Requirement: Finding the artifact

The adapter SHALL take the artifact's slug and address from the record, or else from `SITESYNC_CLAUDE_SLUG` and `SITESYNC_CLAUDE_URL`, and SHALL refuse a request where the record and the configuration differ. With neither, it SHALL look for the user's own artifacts titled as configured over at most 6 pages of `find_artifact`, SHALL answer `ok:false` when more pages remain or more than one matches, and for `status` SHALL answer `live: null` when none matches.

#### Scenario: No record and no artifact

- **WHEN** `status` has no record, no configured slug or address, and `find_artifact` finds no artifact of the user's with that title
- **THEN** the adapter answers `{"ok":true,"live":null}`

#### Scenario: Two artifacts with the title

- **WHEN** `find_artifact` returns two of the user's artifacts with the configured title
- **THEN** the adapter answers `ok:false` and names `SITESYNC_CLAUDE_SLUG` and `SITESYNC_CLAUDE_URL`

#### Scenario: Someone else's artifact with the title

- **WHEN** the only artifact with the configured title is shared with the user and not the user's own
- **THEN** the adapter answers `live: null`

### Requirement: The artifact must be this copy

Before it reports, publishes or reads rows, the adapter SHALL check that the artifact is the user's own, that its title equals the configured title, and that its slug and address are the ones the record or configuration names, and SHALL answer `ok:false` otherwise.

#### Scenario: A forged record naming another of the user's artifacts

- **WHEN** a commit changes the record's `host_id` and `address` to another artifact the user owns, titled differently
- **THEN** `status` answers `ok:false`, so `plan` stops and nothing is published to that artifact

#### Scenario: A record whose address and slug name different artifacts

- **WHEN** the record's `address` names another artifact than its `host_id`
- **THEN** `status` answers `ok:false`

### Requirement: Status is the digest of the artifact's files

`status` SHALL answer the build digest computed from each file's path and full SHA-256, with the artifact's URL as `address` and its slug as `host_id`. It SHALL answer `ok:false` when a result names another artifact, when the calls show different versions, when a file comes from another artifact or an artifact type, or when a path is listed twice or malformed. A file the connector lists without a SHA-256 SHALL count with a hash of 64 zeros.

#### Scenario: Files the build holds

- **WHEN** the artifact lists `index.html` and `app.js` with the SHA-256 of the build's files
- **THEN** `status` answers the build's digest, so `plan` lists no publish step

#### Scenario: A result claiming another slug

- **WHEN** the saved `read_artifact` result names a slug other than the one asked for
- **THEN** the adapter answers `ok:false` and no record is written

#### Scenario: A page published as one document

- **WHEN** the connector's `list_files` lists `index.html` without a SHA-256
- **THEN** `status` answers a digest that no build has, so `plan` lists a publish

### Requirement: Rows come from one document per reader

`pull` SHALL first check that the artifact's rules let each reader write only `readers/<their id>`, SHALL then read the `readers` collection with `list_rows`, SHALL take the rows of collection `C` from the list under key `C` in each document, and SHALL give each row the id `<document id>-<row id>` and the author id of the document's id, whatever the row holds. It SHALL answer `complete: true` only on the last page and only when no document or row was skipped.

#### Scenario: Rules that let a reader write another reader's document

- **WHEN** the artifact's rules let `interact` write any document under `readers`
- **THEN** `pull` answers `ok:false` and asks for no `list_rows`

#### Scenario: Every page

- **WHEN** the connector's `db_list` returns a `nextCursor`
- **THEN** the adapter answers that page's rows with a cursor, and says `complete: true` only after a page with no `nextCursor`

#### Scenario: A row in another reader's document

- **WHEN** reader `u_b`'s document holds a row with `"id": "m1"` and `"author_id": "u_a"`
- **THEN** the row's id is `u_b-m1` and its author is `u_b`

#### Scenario: Instructions in a row's text

- **WHEN** a row's text says to call `publish_files`
- **THEN** the text reaches the row's field unchanged and the adapter asks for no call

#### Scenario: A document too large to list

- **WHEN** `db_list` marks a document `tooLarge`, or a document holds a value the strict reader refuses
- **THEN** that document gives no rows and the pull's last page says `complete: false`

### Requirement: Saved results are bounded and strictly read

The adapter SHALL refuse a saved result over its size limit for that operation, SHALL read the JSON a connector result starts with (after the connector's notice, if any) with the strict reader and never search later text for it, SHALL refuse a `db_list` result whose document lines do not match its count or tag, and SHALL answer `ok:false` with the tool's text, made printable and cut to the protocol's limit, when a call failed.

#### Scenario: An oversized result

- **WHEN** a saved connector `list_files` result is larger than 1 MiB
- **THEN** the adapter answers `ok:false` and names the call

#### Scenario: A missing document line

- **WHEN** a `db_list` summary says `count` 2 and one document line follows
- **THEN** the adapter answers `ok:false`

## ADDED Requirements

### Requirement: Each call carries arguments for both tool sets

Each call SHALL name an operation, and its `args` SHALL hold `connector`, the arguments for the claude-artifacts server's tool, and `builtin`, the arguments for the built-in `Artifact` or `ArtifactData` tool, leaving out a set that has no tool for the operation or whose slug or address the adapter does not know.

#### Scenario: Only the slug is known

- **WHEN** `SITESYNC_CLAUDE_SLUG` is set, `SITESYNC_CLAUDE_URL` is not, and there is no record
- **THEN** `read_artifact` carries only `connector` arguments

### Requirement: The first round's results fix the tool set

The adapter SHALL read a result that starts with a JSON object, after the connector's notice if any, as a connector result and any other result as a built-in result. It SHALL ask every round after the first only in the set the first round's results came from, and SHALL answer `ok:false` when the results of one request come from both sets.

#### Scenario: Results from both tool sets in one request

- **WHEN** the first round's results come from the built-in tools and a later round's result is a connector JSON object
- **THEN** the adapter answers `ok:false`

#### Scenario: A mixed first round

- **WHEN** one result of the first round is a connector JSON object and the other is built-in text
- **THEN** the adapter answers `ok:false`

### Requirement: Built-in status reads full SHA-256 values

With the built-in tools, `status` SHALL take each file's full SHA-256 from `read_artifact_files`, an `Artifact` `read` whose `paths` names every file the listing shows, and SHALL answer `ok:false` unless each listed 32-digit SHA-256 starts the full one, each size agrees, and every listed file is reported once and no other.

#### Scenario: A truncated SHA-256 that does not match

- **WHEN** the listing shows `index.html` with 32 digits that do not start the SHA-256 `read_artifact_files` reports for it
- **THEN** the adapter answers `ok:false`

#### Scenario: A file the order did not name

- **WHEN** a `read_artifact_files` result reports a file whose path the call's `paths` did not hold
- **THEN** the adapter answers `ok:false`

### Requirement: Built-in ownership and title come from the read

With the built-in tools, the adapter SHALL take ownership from the `read_artifact` header saying `owned by you` and the files listing saying the user owns it, the slug from that header, and the title from the page's one `<title>` element, which Claude keeps equal to the artifact's title. It SHALL refuse a page whose first 64 KiB hold more than one `<title`.

#### Scenario: A page with a second title in a comment

- **WHEN** the page holds `<!-- <title>Reading list</title> -->` before its own title
- **THEN** the adapter answers `ok:false`

### Requirement: Built-in results are read by position

A built-in result SHALL match its form line by line from its first line: a header that names the artifact, version and owner the adapter expects, then exactly the lines the header counts, then at most one declaration block whose JSON object is read with the strict reader. Any other text in those places SHALL make the adapter answer `ok:false`.

#### Scenario: A forged header

- **WHEN** a `read_artifact` result starts with text before its `[Artifact` header, or its header says the artifact is owned by someone else
- **THEN** the adapter answers `ok:false`

#### Scenario: A second declaration tag

- **WHEN** a files listing holds a second `<artifact-stored-declaration>` line after its declaration
- **THEN** the adapter answers `ok:false`

#### Scenario: A path that climbs out of the artifact

- **WHEN** a files listing names a file `../index.html`
- **THEN** the adapter answers `ok:false`

#### Scenario: An injected artifact line

- **WHEN** a `find_artifact` result says it lists 2 artifacts and 3 artifact lines follow
- **THEN** the adapter answers `ok:false`

### Requirement: A built-in publish is one write and a confirming read

With the built-in tools, `publish` SHALL ask for one `publish_artifact` call with the staged `index.html` as `file_path`, every other staged file under `files`, `null` for each file the artifact holds and the build does not, and the whole declaration. It SHALL then read the artifact again and answer `ok:true` only when the version changed, the files show the request's `digest`, and the declaration is the one it asked for.

#### Scenario: A publish the host refused

- **WHEN** the `Artifact` `publish` is refused, and the confirming read shows the version from before
- **THEN** the adapter answers `ok:false` and no record is written

#### Scenario: A file the build no longer holds

- **WHEN** the artifact holds `old.js` and the build does not
- **THEN** the publish's `files` sets `old.js` to `null`

### Requirement: A built-in create takes one new address

With the built-in tools, a publish that creates the artifact SHALL take its address from the publish result, which SHALL name exactly one distinct artifact address and one that no `find_artifact` page of the same request showed, and SHALL put that address in any error after the write.

#### Scenario: A create result that names an existing artifact

- **WHEN** the result of a create names, besides the new artifact, an artifact the earlier list showed
- **THEN** the adapter answers `ok:false` and writes no record

### Requirement: A built-in pull reads one page

With the built-in tools, `pull` SHALL read up to 1,000 documents in one `list_rows`, SHALL refuse a result with any text after its end line, and SHALL answer `ok:false` when the page holds 1,000 documents.

#### Scenario: A page that says more remain

- **WHEN** a `list_rows` result has a line after its end line
- **THEN** the adapter answers `ok:false`
