# claude-adapter Specification

## Purpose

The Claude artifact adapter publishes a site's build to an artifact the user owns and reads the rows readers write to its database, entirely through tool calls an agent makes for it, and treats every saved result as hostile input.

## Requirements

### Requirement: Every host operation goes through the agent step

The adapter SHALL answer `describe` with `agent: true` and access `write`, SHALL open no network connection and start no program, and SHALL answer `status`, `publish` and `pull` either with tool calls for the claude-artifacts connector or, once the saved results of every call it asked for are given, with the protocol answer. Its read tools SHALL be `list_artifacts`, `get_artifact`, `list_files`, `read_declaration` and `db_list`, and its write tools `publish_files` and `declare_capabilities`.

#### Scenario: Plan stops for the agent

- **WHEN** `sitesync plan --copy claude` runs for a site whose record names an artifact
- **THEN** the adapter asks for `get_artifact`, `list_files` and `read_declaration` with that slug, and sitesync exits 4 with a work order

#### Scenario: A round that is not the one the adapter asked for

- **WHEN** a request carries a round whose calls differ from the calls the adapter would ask for at that point
- **THEN** the adapter answers `ok:false` and asks for nothing

### Requirement: Finding the artifact

The adapter SHALL use the record's `host_id` as the artifact's slug, or else the slug in `SITESYNC_CLAUDE_SLUG`, and SHALL refuse a request where both are given and differ. With neither, it SHALL look for the user's own artifacts whose title equals the configured title, over at most 6 pages of `list_artifacts`, SHALL answer `ok:false` when more pages remain or more than one artifact matches, and for `status` SHALL answer `live: null` when none matches.

#### Scenario: No record and no artifact

- **WHEN** `status` has no record, no configured slug, and `list_artifacts` finds no artifact of the user's with that title
- **THEN** the adapter answers `{"ok":true,"live":null}`

#### Scenario: Two artifacts with the title

- **WHEN** `list_artifacts` returns two of the user's artifacts with the configured title
- **THEN** the adapter answers `ok:false` and names `SITESYNC_CLAUDE_SLUG`

#### Scenario: Someone else's artifact with the title

- **WHEN** the only artifact with the configured title is shared with the user and not the user's own
- **THEN** the adapter answers `live: null`

### Requirement: The artifact must be this copy

Before it reports, publishes or reads rows, the adapter SHALL check that the artifact is the user's own (`read_declaration` answers only for the owner) and that its title equals the configured title, and SHALL answer `ok:false` otherwise.

#### Scenario: A forged record naming another of the user's artifacts

- **WHEN** a commit changes the record's `host_id` to the slug of another artifact the user owns, titled differently
- **THEN** `status` answers `ok:false`, so `plan` stops and nothing is published to that artifact

### Requirement: Status is the digest of the artifact's files

`status` SHALL answer the build digest computed from the path and SHA-256 that `list_files` gives for each file, with the artifact's URL as `address` and its slug as `host_id`. It SHALL answer `ok:false` when a result names another slug, when the calls show different versions, when a file comes from another artifact or an artifact type, or when a path is listed twice or malformed. A file listed without a SHA-256 SHALL count with a hash of 64 zeros.

#### Scenario: Files the build holds

- **WHEN** `list_files` lists `index.html` and `app.js` with the SHA-256 of the build's files
- **THEN** `status` answers the build's digest, so `plan` lists no publish step

#### Scenario: A result claiming another slug

- **WHEN** the saved `get_artifact` result names a slug other than the one asked for
- **THEN** the adapter answers `ok:false` and no record is written

#### Scenario: A page published as one document

- **WHEN** `list_files` lists `index.html` without a SHA-256
- **THEN** `status` answers a digest that no build has, so `plan` lists a publish

### Requirement: Publish is conditional

`publish` SHALL check that the staged folder still has the request's digest, SHALL read the artifact again and refuse when its digest is neither the request's `from` nor its `digest`, and, when its digest is `from`, SHALL then ask for one `publish_files` call that names every staged file by absolute path, with the version it read as `base_version` and `mode: "replace"`.

#### Scenario: Someone published after the plan

- **WHEN** the artifact's digest when `publish` reads it differs from both `from` and the request's `digest`
- **THEN** the adapter answers `ok:false` and asks for no write call

#### Scenario: The staging folder changed

- **WHEN** a staged file's bytes differ from those the request's digest covers
- **THEN** the adapter answers `ok:false` and asks for no call

### Requirement: The page's title is the artifact's title

Before it asks for any call, `publish` SHALL read the `<title>` element of the staged build's `index.html` and SHALL answer `ok:false`, naming both titles, when that title differs from the configured title.

#### Scenario: A page titled differently

- **WHEN** the configured title is `Reading list` and the build's `index.html` has `<title>Reading list - demo</title>`
- **THEN** the adapter answers `ok:false`, names both titles, and asks for no call

#### Scenario: A page titled as configured

- **WHEN** the build's title is `Tea &amp; toast` and the configured title is `Tea & toast`
- **THEN** the publish goes on as before

### Requirement: The page's title is read strictly

The adapter SHALL read the title from at most the first 64 KiB of `index.html` and decode its character references. It SHALL answer `ok:false` when that prefix has no complete title element, or when the title holds `<`, a named reference other than `amp`, `lt`, `gt`, `quot` and `apos`, or a control or bidirectional formatting character, starts or ends with white space, or is over 200 characters.

#### Scenario: A page with no title

- **WHEN** the build's `index.html` has no `<title>` element
- **THEN** the adapter answers `ok:false` and asks for no call

#### Scenario: A title with a control character

- **WHEN** the build's title holds `&#27;`
- **THEN** the adapter answers `ok:false` and asks for no call

### Requirement: Publish keeps sharing and creates only a new artifact

The adapter SHALL never ask for a call that changes who can see an artifact; on a republish it SHALL pass the read value it read as `shared_live` when that is not `owner`. Without a record or a configured slug, `publish` SHALL only create an artifact, and SHALL refuse when one of the user's artifacts already has the title.

#### Scenario: A republish of a shared artifact

- **WHEN** the artifact shows `from`, at version `v7`, and is shared with the organization
- **THEN** the adapter asks for `publish_files` with the slug, `base_version` `v7`, `mode` `replace` and `shared_live` `org`

#### Scenario: An artifact with the title but no record

- **WHEN** `publish` has no record and no configured slug, and an artifact of the user's has the title
- **THEN** the adapter answers `ok:false`, names `SITESYNC_CLAUDE_SLUG`, and asks for no write call

### Requirement: The reader layout's database is declared when missing

After a publish, when the page declares no database, the adapter SHALL ask for `declare_capabilities` with the reader layout's rules and every capability the page already declares. A page that declares a database SHALL keep its declaration.

#### Scenario: A first publish

- **WHEN** `publish` has `from: null` and no artifact has the title
- **THEN** the adapter asks for `publish_files` with the configured title and no slug, then for `declare_capabilities` with the version the publish returned, then answers the new artifact's URL and slug

#### Scenario: A page that declares its own database

- **WHEN** the page declares a database with rules of its own
- **THEN** a publish asks for no `declare_capabilities`

### Requirement: Rows come from one document per reader

`pull` SHALL first check that the artifact's rules let each reader write only `readers/<their id>`, SHALL then read the `readers` database collection a page at a time with `db_list`, SHALL take the rows of collection `C` from the list under key `C` in each document, and SHALL give each row the id `<document id>-<row id>` and the author id of the document's id, whatever the row holds. It SHALL answer `complete: true` only on the last page and only when no document or row was skipped.

#### Scenario: Rules that let a reader write another reader's document

- **WHEN** the artifact's rules let `interact` write any document under `readers`
- **THEN** `pull` answers `ok:false` and asks for no `db_list`

#### Scenario: Every page

- **WHEN** `db_list` returns a `nextCursor`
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

The adapter SHALL refuse a saved result over its size limit for that tool, SHALL read the JSON a result starts with (after the connector's notice, if any) with the strict reader and never search later text for it, SHALL refuse a `db_list` result whose document lines do not match its count or are not closed by the tag its summary opened, and SHALL answer `ok:false` with the connector's text, made printable and cut to the protocol's limit, when a call failed.

#### Scenario: An oversized result

- **WHEN** a saved `list_files` result is larger than 1 MiB
- **THEN** the adapter answers `ok:false` and names the call

#### Scenario: A missing document line

- **WHEN** a `db_list` summary says `count` 2 and one document line follows
- **THEN** the adapter answers `ok:false`

### Requirement: A row's author name is the reader's own text

`pull` SHALL answer a row's top-level `author_name` as the row's author name when it is text that meets the author-name rule of the `row-merge` capability, and SHALL treat it as text the reader wrote, never as an identity. Any other `author_name` SHALL give no name, and the row SHALL be read as if it had none.

#### Scenario: A reader's name

- **WHEN** reader `u_a`'s document holds a row with `"id": "m1"` and `"author_name": "Imani"`
- **THEN** the row's author id is `u_a` and its author name is `Imani`

#### Scenario: A row with no name

- **WHEN** a row has no `author_name`, or it is null or empty
- **THEN** the row has an author id and no author name

#### Scenario: A name that is not text

- **WHEN** a row's `author_name` is a number, true, false, a list or an object
- **THEN** the row is read with no author name, is not skipped, and the read's completeness does not change

#### Scenario: A name that breaks the rule

- **WHEN** a row's `author_name` is 101 characters, or holds a newline
- **THEN** the row is read with no author name and is not skipped

### Requirement: Author keys in a row never set its author

`pull` SHALL ignore a row's `author_id` and `author` keys, of any type, and SHALL give the row the author id of its document whatever they hold. They SHALL never become fields or make the adapter skip the row.

#### Scenario: A row that claims another reader's name and id

- **WHEN** reader `u_b`'s document holds a row with `"id": "m1"`, `"author_name": "Imani"`, `"author_id": "u_a"` and `"author": {"id": "u_a"}`, and `Imani` is the name reader `u_a` uses
- **THEN** the row's id is `u_b-m1`, its author id is `u_b`, its author name is `Imani`, and its fields hold none of the three keys

### Requirement: A publish checks the plan itself

The adapter's `describe` answer SHALL say `checks_from: true`. When the artifact's digest that `publish` reads is the request's `digest`, `publish` SHALL ask for no write call and SHALL answer the artifact's address and slug.

#### Scenario: The artifact already shows the build

- **WHEN** the artifact's digest when `publish` reads it is the request's `digest`
- **THEN** the adapter answers `ok:true` with the artifact's address and slug and asks for no write call

#### Scenario: No record, and an artifact with the title

- **WHEN** a request has no record, `SITESYNC_CLAUDE_SLUG` is not set, and an artifact has the configured title, even one that shows the request's `digest`
- **THEN** `publish` answers `ok:false` and asks for no write call, so `plan` then `apply` writes the record through a `record` step
