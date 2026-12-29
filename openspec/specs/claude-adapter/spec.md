# claude-adapter Specification

## Purpose

The Claude artifact adapter publishes a site's build to an artifact the user owns and reads the rows readers write to its database, entirely through tool calls an agent makes for it, and treats every saved result as hostile input.

## Requirements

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

With the built-in tools, a `status` that makes the full read SHALL take each file's full SHA-256 from `read_artifact_files`, an `Artifact` `read` whose `paths` names every file the listing shows, and SHALL answer `ok:false` unless each listed 32-digit SHA-256 starts the full one, each size agrees, and every listed file is reported once and no other.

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

### Requirement: A built-in publish writes, then reads to confirm

With the built-in tools, `publish` SHALL ask for one or more `publish_artifact` calls, the first with the staged `index.html` as `file_path`, the whole declaration, other staged files under `files`, and `null` for each file the artifact holds and the build does not. It SHALL then read the artifact again and answer `ok:true` only when the version changed, the files show the request's `digest`, and the declaration is the one it asked for.

#### Scenario: A publish the host refused

- **WHEN** the `Artifact` `publish` is refused, and the confirming read shows the version from before
- **THEN** the adapter answers `ok:false` and no record is written

#### Scenario: A file the build no longer holds

- **WHEN** the artifact holds `old.js` and the build does not
- **THEN** the first publish's `files` sets `old.js` to `null`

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

### Requirement: A built-in publish is compared in its host form

The adapter's `describe` SHALL say `status_build: true`. With the built-in tools, when the artifact's files show exactly the build's digest with `index.html` inside any skeleton the built-in tool is known to have used, `status` and `publish` SHALL treat the artifact as showing the build's digest. Other files SHALL count as their own digest. The connector's comparison SHALL not change.

#### Scenario: The artifact shows the wrapped build

- **WHEN** a built-in publish stored the build's `index.html` inside the newest known skeleton and every other file unchanged, and `plan` asks for `status`
- **THEN** the adapter answers the build's digest, so `plan` lists no publish

#### Scenario: A copy stored in an older skeleton

- **WHEN** a built-in copy was published before the tool changed its skeleton, so its `index.html` is the build's page inside an older known skeleton, and `plan` asks for `status`
- **THEN** the adapter answers the build's digest, so `plan` lists no publish

#### Scenario: A page that only looks wrapped

- **WHEN** the artifact's `index.html` is a known skeleton around content other than the build's `index.html`, or a known skeleton around the build's page with text added
- **THEN** `status` answers a digest other than the build's, and a confirming read after a publish refuses it

#### Scenario: The wrapper changes

- **WHEN** a built-in publish stores `index.html` inside a skeleton the adapter does not know
- **THEN** the confirming read answers `ok:false`, says the page is neither the build nor its host form, names the file that lists the known skeletons, and no record is written

#### Scenario: A status request whose build does not match its digest

- **WHEN** a `status` request's `dir` holds files whose build digest is not the request's `digest`, is not a plain absolute path, or is a symbolic link, or only one of `dir` and `digest` is given
- **THEN** the adapter answers `ok:false` and asks for no call

### Requirement: A built-in listing that shows the build answers status

With a record and the build, and a build page that shows the configured title as a stored page would, `status` SHALL first ask only for `list_artifact_files`. When that built-in listing, for the record's address and owned by the user, lists exactly the build's paths with each size and 32-digit SHA-256 prefix equal to one known host form, `status` SHALL answer from it: the build's digest, the listed declaration, and the record's address and slug.

#### Scenario: A copy that shows its build

- **WHEN** a built-in copy with a record shows the build that `plan` compares it with
- **THEN** `status` asks for `list_artifact_files` alone, the page is never read, and `plan` lists no step

#### Scenario: A listed copy in an older skeleton

- **WHEN** a built-in copy with a record holds the build's page inside an older known skeleton
- **THEN** `status` answers from the listing alone, and `plan` lists no step

### Requirement: Every other read is the full read

`status` SHALL make the full read whenever the listing does not show the build, including a connector result and a file listed without a SHA-256, and SHALL fail when the listing cannot be parsed. After a listing-only request, the full read SHALL reuse that listing, ask for the rest in one round, and fail unless each version it reads equals the listing's. `publish`, the read that confirms a publish, `pull` and `restore` SHALL make the full read.

#### Scenario: A changed build

- **WHEN** the build differs from the files the listing shows
- **THEN** `status` reads the page and the files in one round after the listing, without asking for the listing again, and `plan` lists a publish

#### Scenario: A changed connector build

- **WHEN** a connector copy with a record and the build answers the listing-only request with a listing that differs from the build
- **THEN** `status` asks for the artifact and its declaration in one round, without asking for the listing again, and `plan` lists a publish

#### Scenario: A publish between the listing and the page read

- **WHEN** the page read after a reused listing shows another version than the listing
- **THEN** `status` answers `ok:false` saying the artifact changed while it was read

#### Scenario: A listing that hides a SHA-256

- **WHEN** the listing shows a file without its SHA-256
- **THEN** the listing does not pass for the build, and the full read decides

#### Scenario: A record whose slug names another artifact

- **WHEN** a record pairs the copy's address with the slug of another artifact the user owns
- **THEN** `status` may report the copy as current, and a `pull` refuses the copy after its page read names the real slug

### Requirement: Describe reports the artifact host's limits

The Claude adapter's `describe` SHALL say `"paths":"exact"` and SHALL report in `limits` the most files one artifact version holds (511), the most bytes in one file (23,000,000), the most bytes in one copy (256,000,000), and in `types` the file extensions the artifact host serves. The adapter's own publish checks SHALL use the same values.

#### Scenario: The describe answer

- **WHEN** the core asks the Claude adapter for `describe`
- **THEN** the answer says `"paths":"exact"`, `limits.files` 511, `limits.file_bytes` 23000000, `limits.bytes` 256000000, and `limits.types` holding `html`, `css`, `js`, `json`, `png`, `svg`, `webp` and `woff2` but not `vtt`

#### Scenario: A build the core let through that the adapter would refuse

- **WHEN** a `publish` request's staged build holds 512 files
- **THEN** the adapter answers `ok:false` with no call, naming the 511-file limit

### Requirement: A large built-in publish takes several calls

A built-in publish SHALL send at most 255 files and 64,000,000 bytes in one `publish_artifact` call, and SHALL use the fewest calls that fit. Each call after the first SHALL go to the address the first call's result names, with `index.html` again as `file_path` and the next files under `files`. The adapter SHALL ask for a later call only after the earlier one succeeded, and after any failed call SHALL ask for no further publish and answer from the confirming read.

#### Scenario: A build of 400 files

- **WHEN** a built-in publish stages 400 files
- **THEN** the adapter asks for two `publish_artifact` calls to the same address, the first sending `index.html` and 254 other files, the second `index.html` and the remaining 145, and answers `ok:true` only when the confirming read shows the whole build's digest

#### Scenario: The second call of a publish fails

- **WHEN** the first of two `publish_artifact` calls succeeds and the second fails
- **THEN** the adapter makes no further call, the confirming read shows a digest other than the build's, and the adapter answers `ok:false` so no record is written

### Requirement: The adapter reports the schema stored with each row

The adapter SHALL answer `describe` with `row_schema: true`, and SHALL send each pulled row's `schema` as the positive integer the reader's document holds for that row under `_schema`, and none when the document holds none or holds anything else. A key `schema` in the document stays a field. A `restore` request that carries `schema` SHALL write it as `_schema` in every restored row.

#### Scenario: A row stored by a page at schema 2

- **WHEN** a row in a reader's document holds `"_schema": 2`
- **THEN** the pull row carries `"schema": 2`

#### Scenario: A row stored before schemas were numbered

- **WHEN** a row in a reader's document holds no `_schema`
- **THEN** the pull row carries none

#### Scenario: A field named schema

- **WHEN** a row in a reader's document holds `"schema": "contact-v2"` and `"_schema": 3`
- **THEN** the pull row carries `"schema": 3` and the field `schema` with `contact-v2`

#### Scenario: A restore at schema 2

- **WHEN** a `restore` request carries `"schema": 2`
- **THEN** every row the adapter writes into a reader's document holds `"_schema": 2`

### Requirement: A key the page keeps for itself never becomes a field

`pull` SHALL ignore every key of a row in a reader's document that starts with `_`, of any type, such as `_schema` or a version key the page writes. Such a key SHALL never become a field and SHALL never make the adapter skip the row. `_schema` keeps its meaning as the row's schema number.

#### Scenario: A row with a version key

- **WHEN** a row in a reader's document holds `"_schema": 1`, `"_version": 3` and `"text": "A made-up note."`
- **THEN** the pull row carries `"schema": 1` and the single field `text`

#### Scenario: A page key that holds a list or object

- **WHEN** a row in a reader's document holds `"_version": {"base": 2}` and `"_seen": [1, 2]` beside its fields
- **THEN** the row is pulled with its fields and neither key, and nothing is skipped
