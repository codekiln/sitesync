# Design

## Context

See `proposal.md` for why. The core already speaks the agent step (`openspec/specs/adapter-protocol`, "Agent step"; `docs/adapters.md`, "The agent step"): an adapter whose `describe` says `agent: true` may answer a request with `{"ok":true,"needs":[{"tool":…,"args":…}]}`. The core checks every call against the adapter's `tools` allowlist (a write tool only in a `publish` during `apply`), writes a work order and exits 4. The agent makes the calls, saves each raw output with `sitesync result`, and runs `sitesync resume`, which sends the same request again with `rounds: [{calls, results: [{ok, output}]}]`. A request may take 10 rounds of 20 calls; a saved result is at most 16 MiB of UTF-8.

`apply` asks `status` before a publish, sends `publish`, and asks `status` again; the record is written only when that last `status` shows the planned digest. The `status` after a first publish still carries `record: null`, because the record is read before the step starts. When a write call has no saved result, `resume` asks `status` first.

The claude-artifacts connector's tools, as this change uses them (names without the client's prefix, such as `mcp__claude-artifacts__` in Claude Code):

| Tool | Arguments used | Result used |
| --- | --- | --- |
| `list_artifacts` | `query`, `limit`, `cursor` | JSON: `artifacts` (each with `slug`, `title`, `rel`, `soft_deleted`), `next_cursor` |
| `get_artifact` | `slug` | JSON: `slug`, `url`, `version`, `title`, `read` |
| `list_files` | `slug` | JSON: `slug`, `version`, `files` (each with `path`, `sha256`, and for a file from elsewhere `ref` or `of_type`) |
| `read_declaration` | `slug` | JSON: `slug`, `version`, `capabilities`; answers only for the artifact's owner |
| `publish_files` | `slug`, `base_version`, `title`, `icon`, `mode`, `files: [{as, path}]`, `shared_live`, `artifact_title` | JSON with `slug`, `url`, `version` (and `appliedOver`, `capabilities`, `history`) |
| `declare_capabilities` | `slug`, `base_version`, `capabilities` | JSON with `version` |
| `db_list` | `slug`, `collection`, `limit`, `cursor` | a JSON summary (`count`, `nextCursor`), then one document per line inside an `<untrusted-document-…>` tag, or `{"docs":[],"nextCursor":""}` when empty |

A result may begin with a notice line before its JSON (for example when others wrote to the artifact).

## Goals / Non-Goals

**Goals:**

- A Claude copy is planned, published and pulled with the same commands as a Pages copy; only the agent step is added.
- A publish never overwrites a change someone made after `plan`, never changes sharing, and never sends a file that is not in the planned build.
- A reader can add or change only rows attributed to that reader.
- Results stay small enough to pass through an agent's context.
- Tests run with recorded results and no network.

**Non-Goals:**

- Rows from artifact comments. `read_all_comments` asks the user before each read, so it does not fit an unattended pull; a later change can add it.
- The browser module's storage backend for a Claude artifact. This change defines the layout that backend will write.
- Artifacts made from an artifact type, and files that come from another artifact.
- Changing sharing, deleting artifacts, or writing to the database.
- Showing why a row was skipped after a pull that succeeds: the core prints an adapter's standard error only on failure.

## Decisions

### 1. A separate crate that only parses

`crates/sitesync-claude` holds a library and the binary `sitesync-claude`. It depends on `sitesync-sdk` alone (strict JSON, SHA-256, `digest_folder`, the protocol's patterns), forbids unsafe code, has no build script, and starts no program. Every answer is a pure function of the request line, the environment and the staged folder, which makes it easy to test with recorded results.

- Alternative: speak the connector's protocol directly. Rejected: the connector is reachable only through the agent's session and its sign-in, and the core already has the agent step for exactly this.

### 2. Configuration from the environment

| Name | Meaning | Rule |
| --- | --- | --- |
| `SITESYNC_CLAUDE_TITLE` | The artifact's title, used to create it and to find it without a record | Default: the site's name. 1 to 200 printable characters |
| `SITESYNC_CLAUDE_SLUG` | Pin the artifact; needed to publish over an artifact that has no record | Optional. A slug: 36 characters, lowercase hex and `-` in the UUID shape |
| `SITESYNC_CLAUDE_ICON` | The tab icon on create | Default `page`. 1 to 32 lowercase letters |

A per-site entry in the adapters file (`<site folder>#claude`) gives one site its own title or slug.

### 3. Status computes the digest from `list_files`

`list_files` gives each file's path and SHA-256, which is exactly what the build digest needs (one line `<path>\0<hex>\n` per file, sorted). So `status` needs no marker file and no file content passes through the agent: the result is about 150 bytes per file.

- A file with `ref` or `of_type` comes from elsewhere; `status` answers `ok:false`, since sitesync cannot publish over it.
- A file without `sha256` (a page published as one document) counts with 64 zeros. That digest matches no build, so `plan` lists a publish; the publish's `base_version` still makes it conditional.
- `get_artifact` gives the URL (`address`), the title and the `read` value; `list_files` gives the files; `read_declaration` gives the capabilities. All three are asked in one round; differing versions mean the artifact changed between the calls, and the answer is `ok:false` ("run the command again").
- The live run confirmed that the SHA-256 `list_files` reports is the SHA-256 of the bytes `publish_files` sent, before and after a republish.
- Alternative: a `.sitesync-digest` file in the artifact, as on Pages. Rejected: it would be a file outside the build that `mode: "replace"` removes, the digest it claims could differ from what is served, and the hashes are already there.

### 4. Finding the artifact, and checking it is this copy

The slug is the record's `host_id`, else `SITESYNC_CLAUDE_SLUG`. With neither (a first publish, or the `status` after it), the adapter asks `list_artifacts` with `query` set to the title and `limit` 50, pages with `next_cursor`, and keeps entries with `rel: "mine"`, no `soft_deleted`, and a title equal to the configured one. None: `live: null`. One: that slug. More, or a seventh page: `ok:false`, naming `SITESYNC_CLAUDE_SLUG`. Titles of artifacts shared with the user are other people's text; they are compared, never used.

The record is in git, so a pull request can change its `host_id`. Every request that names a slug therefore checks the artifact before it acts: `read_declaration` succeeds only for the owner, and `get_artifact`'s title must equal the configured title. A record pointed at another of the user's artifacts stops `plan`.

A title match is enough for `status`, which must find the artifact a first publish just created (the core sends that `status` with `record: null`). It is not enough to overwrite: without a record or a configured slug, `publish` only creates, and refuses when an artifact has the title. A crash after a first publish is still finished by the next `plan`, which sees the planned digest and makes a `record` step.

### 5. Rounds

The adapter works out the calls each round should hold from the results before it, and refuses a request whose rounds hold other calls.

- `status`: [`list_artifacts` pages, when there is no slug] → `get_artifact` + `list_files` + `read_declaration` → answer.
- `publish`: check the staged folder → with a slug: `get_artifact` + `list_files` + `read_declaration`, compare with `from`, `publish_files`; without one: `list_artifacts` pages, `publish_files` to create → [`declare_capabilities`, when the page declares no database] → answer.
- `pull`: on the first page, `get_artifact` + `read_declaration` and the rules check → `db_list` → answer one page. Later pages ask only `db_list`.

### 6. Publish

- The staged folder is digested again with the core's function and must equal the request's `digest`; it must hold `index.html`, at most 256 files, none over 32 MiB, 64 MiB in all (the connector's limits; `describe` reports 64 MiB).
- Republish: `{"slug", "base_version": <version read in this request>, "mode": "replace", "files": [{"as": <path>, "path": <dir>/<path>}]}`, plus `shared_live` when `read` is `users`, `org` or `public`, and `artifact_title` (the checked title) when it is `public`. `mode: "replace"` removes the artifact's own files that the build no longer holds, so the next `status` shows exactly the build. `base_version` makes the write conditional at the host: a publish between our read and the write is refused. `shared_live` changes nothing: the connector refuses the call when it does not match the artifact's sharing, so a forged `read` value can only make the publish fail.
- Create: `{"title", "icon", "files"}`.
- Then, when the page declares no database (always on create), `declare_capabilities` with `base_version` from the publish result, every capability the page declares, and `{"db": {"rules": [{"path":"readers","read":"view","write":"admin"},{"path":"readers/{self}","read":"view","write":"interact"}]}, "user": {}}`. A page that declares a database keeps its own rules; `pull` checks them. If the declaration fails or has no saved result, the publish still answers, and the next publish or `pull` says what is missing.
- The answer is the URL and slug from the publish result; on republish the slug must be the one asked for.
- The connector reads files from disk, so no file content passes through the agent's context, though the agent's client may read each file before sending it.

### 7. The reader layout and pull

```text
readers/<reader id>   one document per reader; the id is the reader's user id
  {"<collection>": [{"id": "m1", "created_at": "2026-12-14T15:04:05Z", "<field>": …}, …], …}
```

- Rules: `readers` read `view`, write `admin`; `readers/{self}` read `view`, write `interact`. Only the reader (or the owner) can write a reader's document.
- Before the first page, `pull` checks the declaration: every rule on `readers` or below it must be `readers` written by `admin` or `owner`, or `readers/{self}` written by `interact`, and both must be present. Otherwise a reader could write another reader's document, and the author ids could not be trusted.
- A pull asks `db_list` with `collection: "readers"` and `limit: 10`, so a page stays small. Each document's id must match `[A-Za-z0-9_]{1,64}`; each row's `id` must match `[A-Za-z0-9_-]{1,64}`. The protocol row is `{"id": "<reader>-<row>", "at": <created_at>, "author": {"id": <reader>}, "fields": <the row's other keys>}`. Since a reader id has no `-`, the first `-` splits the id, so two readers cannot make the same id. The core keeps only declared fields, so `author_id` or `host` in a row cannot set the origin.
- A field value must be text, a number, true, false or null, so a row cannot nest past the protocol's depth limit. `created_at` must be text; it is the reader's own claim, as on any host where the page writes the time.
- The cursor is `1` or `0` (whether every document and row so far was read) followed by the connector's `nextCursor`. A document marked `tooLarge`, a value that is not a list, a row that is not an object, has a bad id, a repeated id or a nested value, or a document line the strict reader refuses (such as one holding a fraction) is skipped with a note naming the reader, and makes the pull incomplete, so a `state` collection is left unchanged. One reader can hold back a `state` collection this way; the owner fixes or removes that reader's document with the database tools.
- Alternative: one document per row. It avoids rewriting a reader's whole document, but costs a document per row against the artifact's document cap, and the reader id would have to be trusted from the row. One document per reader is what the artifact's own `{self}` rule protects.

### 8. Reading results

- Size limits per saved result: 1 MiB for every tool but `db_list`, which has 4 MiB.
- A result must start with its JSON object, or with the connector's notice (`<artifact-content-authored-by-others/>` and a sentence) followed by the object. Later text is never searched for an object, so an object inside a title or a reminder cannot stand in for the result. For `db_list`, that object is the summary; the tag that follows it names the data block, every line until the matching closing tag must be one JSON document, and the number of lines must equal `count`. A document line cannot forge the closing tag, since every data line starts with `{`. The empty page is `{"docs":[],"nextCursor":""}`.
- A failed call (`ok: false`) turns into `ok:false` with the saved text, made printable and cut to 4 KiB.
- Row text is data. The adapter never derives a call from a result except the slug, version, capabilities and cursor fields named above, each checked.

### 9. The allowlist

```json
"tools": {
  "read": ["list_artifacts", "get_artifact", "list_files", "read_declaration", "db_list"],
  "write": ["publish_files", "declare_capabilities"]
}
```

The core now refuses an adapters file that lists a tool under both, since such a tool would pass as a read tool in every request.

### 10. What the agent is trusted with

The checks above catch an agent's mistakes: a dropped line, an edited hash, a result for another call. They do not stop an agent that sets out to lie, since it writes every result: it could report the planned hashes after a publish it never made, or edit a document's id. The core's allowlist governs only the calls in a work order; it cannot stop the agent's session from making other calls, for example when a row's text asks it to. So the agent is trusted for integrity, and the user should allow the agent's session only these seven tools while it runs sitesync. Rows pass through the agent's context, which is the reason to keep pages small and to treat their text as data.

## Risks / Trade-offs

- [The host may store a file with different bytes than it was given] → the `status` after a publish would then never match, and `apply` writes no record. The live test checks this; the adapter does not paper over it.
- [The agent transcribes results by hand] → a changed or dropped line is caught by the count, the tag, the strict reader and the slug and version checks; a deliberate forgery is not (decision 10).
- [Two artifacts share the title] → refused with a pointer to `SITESYNC_CLAUDE_SLUG`, rather than guessed.
- [The title search lags behind a first publish] → the `status` after it answers `live: null`, `apply` writes no record, and the next `plan` finds the artifact and writes it. A build changed in between is refused, not published to a second artifact, until the slug is configured.
- [Files change between the adapter's check and the client's read] → the `status` after the publish shows another digest and no record is written.
- [Each collection's pull checks the artifact and lists `readers` again] → a site with N collections takes about 2N agent stops for a small database.
- [A connector result format changes] → the adapter answers `ok:false` with the reason; nothing is written.
- [Each pull page needs a round trip through the agent] → pages of 20 documents keep a round small; a large site takes several rounds.
