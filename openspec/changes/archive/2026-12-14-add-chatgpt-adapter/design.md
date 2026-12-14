# Design

## Context

See `proposal.md` for why. The core's agent step is unchanged (`openspec/specs/adapter-protocol`, "Agent step"; `docs/adapters.md`, "The agent step"): an adapter whose `describe` says `agent: true` answers a request with `{"ok":true,"needs":[…]}`; the core checks each call against the adapter's `tools` allowlist (a write tool only in a `publish` during `apply`), writes a work order and exits 4; the agent saves each raw result with `sitesync result`; `sitesync resume` sends the request again with `rounds`. A request may take 10 rounds of 20 calls.

`crates/sitesync-claude` is the model. Its design is `openspec/changes/archive/2026-12-14-add-claude-adapter/design.md`.

A ChatGPT Site is a Cloudflare Worker with an optional D1 database, owned by a ChatGPT account. The agent that can reach it is a Codex session with the Sites plugin. These facts come from the plugin's tool schemas and a read-only run against a private test Site:

| Tool | Arguments used | Result used |
| --- | --- | --- |
| `list_sites` | `role: "owner"`, `limit`, `cursor` | `items` (each with `id`, `title`, `status`, `current_live_url`, `current_user_role`, `access_mode`, `access_policy`), `cursor` |
| `list_site_versions` | `project_id`, `limit: 1` | `items[0]`: `id`, `project_id`, `source.commit_sha`, `deployment_id` |
| `get_environment_variables` | `project_id` | `project_id`, `entries` (`key`, `value`, `is_secret`), `revision` |
| `get_deployment_status` | `project_id`, `deployment_id` | `id`, `project_id`, `version_id`, `type`, `status`, `env_set_revision`, `url`, `failure_message` |
| `read_database_table_rows` | `project_id`, `binding_name`, `table_name`, `limit` (1 to 25), `offset` (0 to 10,000) | `project_id`, `binding_name`, `table_name`, `columns`, `rows`, `offset`, `has_more`, `model_projection` (`truncated`, `truncated_values`, `omitted_columns`, `omitted_rows`, `next_offset`) |
| `update_environment_variables` | `project_id`, `set_values` | `revision` |
| `save_site_version` | `project_id`, `commit_sha`, `archive` | the saved version: `id`, `project_id`, `source.commit_sha` |
| `deploy_site_version`, `deploy_private_site_version` | `project_id`, `version_id` | a deployment, as `get_deployment_status` |
| `save_version_and_deploy_private` | `project_id`, `commit_sha`, `archive` | a deployment |

Codex saves a tool's raw result as `{"content":[…],"structuredContent":{…},"isError":false}`. Codex shows each tool as `mcp__codex_apps__sites_<name>`; the work order uses `<name>`.

Two findings shape the design:

- `get_site` returns the Site's service token, `siwc_bypass_bearer_token`, and `create_site` returns a source credential. A saved result is kept in the work order on disk and passes through the agent's context, so the adapter asks for neither tool.
- No plugin tool fetches a page of a private Site as a signed-in visitor, and none reports a digest of the deployed files. `archive_storage.content_hash` hashes the uploaded archive, which the plugin's packager builds; sitesync cannot predict it.

Publishing a Worker build needs the plugin's source helper, `site-workflow.mjs`: it takes the Site's source credential on standard input, pushes the source to the Site's git repository, and writes the archive `save_site_version` takes with the pushed commit. No single tool call publishes a folder.

## Goals / Non-Goals

**Goals:**

- A ChatGPT copy is planned, published and pulled with the same commands as the other copies.
- No credential enters a work order or a request.
- A publish never overwrites a version someone saved after `plan`, never changes sharing, and never sends files outside the planned build.
- A row's author is the member the Site's Worker recorded, whatever the row's data says.
- Results stay small: a row page is at most 25 rows.
- Tests run with recorded results and no network.

**Non-Goals:**

- Creating a Site. The user creates it once with the Sites plugin and names it in `SITESYNC_CHATGPT_PROJECT_ID`.
- The browser module's storage backend for a ChatGPT Site. This change defines the table that backend's Worker writes.
- Sites with a custom domain, and Sites the user edits but does not own.
- Uploaded files (R2).

## Decisions

### 1. A shared crate for the agent step

`crates/sitesync-agent-step` holds what both agent-step adapters need: the strict request reader (`request`), the rounds walker with per-tool size limits (`session`), and finding a result's leading JSON object (`extract`). `sitesync-claude` moves to it without changing behavior; its tests still pass unchanged. Host-specific parsing stays in each adapter.

- Alternative: copy the 400 lines into the new adapter. Rejected: two copies of the round check would drift, and the round check is where a forged result is caught.
- Alternative: put the code in `sitesync-sdk`. Rejected: the SDK is the core, and these are adapter-side helpers the core never calls.

### 2. Configuration from the environment

| Name | Meaning | Rule |
| --- | --- | --- |
| `SITESYNC_CHATGPT_PROJECT_ID` | The Site's project id, as `list_sites` gives it as `id` | Required. `[A-Za-z0-9_]{1,100}` |
| `SITESYNC_CHATGPT_TITLE` | The Site's title, checked on every request | Default: the site's name. 1 to 200 characters, no control character |
| `SITESYNC_CHATGPT_BINDING` | The D1 binding | Default `DB`. `[A-Za-z_][A-Za-z0-9_]{0,63}` |
| `SITESYNC_CHATGPT_TABLE` | The rows table | Default `rows`. Same pattern |

The record's `host_id` is the project id, and must equal `SITESYNC_CHATGPT_PROJECT_ID`; a request without the variable answers `ok:false` and asks for nothing. The record, the site's name and the build's `hosting.json` all come from the repository, so a pull request could point every one of them at another Site the user owns; only the adapters file, outside the repository, may choose the Site.

### 3. Checking the Site is this copy

Every request but `describe` reads `list_sites` (`role: "owner"`, `limit: 50`), paged with `cursor` for at most 4 pages, and keeps the item whose `id` is the project id. It must be `active`, have `current_user_role: "owner"`, the configured title, an `access_mode` of `custom`, `workspace_all`, `public` or `admins_only` (anything else is refused, so the deploy call is never chosen for an audience sitesync does not know), and a `current_live_url` that is `https://<labels>.chatgpt.site`. A Site never deployed has no address, and a record needs one, so the user deploys it once with the plugin.

`list_sites` gives what `get_site` gives without the service token. The adapter still refuses any result that holds a non-null `siwc_bypass_bearer_token`, `source_repository_credential`, `token`, `credential` or `bearer_token` key at any depth outside a table page's rows, and tells the user to delete the work order folder and rotate the credential. The refusal comes after the result was saved, so it limits the damage rather than preventing it; not asking for `get_site` or `create_site` is the prevention.

### 4. Status: a marker in the Site's environment

The adapter keeps two plain environment variables on the Site: `SITESYNC_DIGEST`, the build digest of the last publish, and `SITESYNC_COMMIT`, the source commit that publish pushed. A publish sets them after it pushes the source and before it saves the version, so they are part of the deployment's environment.

`status` asks, in one round, `list_sites` (page 1), `list_site_versions` (`limit: 1`) and `get_environment_variables`; then, when the latest version has a `deployment_id`, `get_deployment_status`. A deployment that is still `pending`, `building` or `publishing` answers `ok:false`, so a second publish is not stacked on a running one. `status` answers `SITESYNC_DIGEST` only when all hold:

- the latest version's `source.commit_sha` equals `SITESYNC_COMMIT`;
- its deployment has `type: "publish"`, `status: "succeeded"`, `version_id` equal to the version's `id`, and `env_set_revision` equal to the variables' `revision`;
- every result names the project id, and neither variable is secret.

Otherwise the Site exists but sitesync cannot tell which build it serves. `status` then answers the SHA-256 of a fixed tag and the latest version's id and commit, its deployment's id and status, the environment revision and the two variables. No build has that digest, so `plan` lists a publish; and it changes when any of those change, so a version saved or deployed after `plan` makes `publish` refuse instead of overwriting it.

- The marker is the adapter's own claim, not a hash of what is served; a user with edit rights on the Site could set it by hand.
- Alternative: the Worker serves `/.sitesync-digest` and the agent fetches it. Rejected for now: a private Site answers only a signed-in browser or a request carrying the service token, and no plugin tool fetches a page.
- Alternative: compare `archive_storage.content_hash`. Rejected: the packager builds the archive, so its hash cannot be computed from the build.

### 5. Publish

The staged folder must be a Sites project as the plugin packages it: `.openai/hosting.json`, whose `project_id` equals the configured Site's, plus the build (`dist/server/index.js` for a Worker, or the static directory the manifest names) and optional `drizzle/` migrations. The site's own build writes all of it; the adapter rewrites nothing, so the deployed files are the digested files. The stage is digested again on every resume and must equal the request's `digest`, at most 64 MiB.

Rounds:

1. Status reads (decision 4); the digest they show must equal `from`, else `ok:false`, "run plan again".
2. `package_site {project_id, dir, checkout, archive}`: a step the agent runs with the Sites plugin's own source helper, not a plugin tool (see below). The adapter names `checkout` as `<dir>.site` and `archive` as `<dir>.tgz`, both inside the gitignored `.sitesync/stage/`. The result is the helper's final JSON. Its `project_id`, `checkout_path` and `archive` must be the ones asked for and `commit_sha` 40 hexadecimal digits. The adapter then reads the checkout itself: its files other than `.git/` must have the staged build's digest, its `HEAD` must be that commit, and the archive must exist.
3. `update_environment_variables {project_id, set_values: [SITESYNC_DIGEST, SITESYNC_COMMIT]}`, both with `is_secret: false`. Other variables are left as they are. The returned revision must be the one read in round 1 plus one, so a change made in between stops the publish.
4. For a Site private to its owner (`access_mode: "custom"`, the owner as the only allowed user, no groups, no external visitors): `save_version_and_deploy_private {project_id, commit_sha, archive}`; the host refuses it for any other audience. For any other known audience: `save_site_version`, whose result must carry the commit, then `deploy_site_version` with the saved version's `id`. These are the calls the plugin's own skill uses for each audience; neither takes an audience argument.
5. While the deployment is running, `get_deployment_status`, until the request's 10 rounds run out; a deployment still running then answers `ok:false`, and the next `plan` sees how it ended. A finished deployment must be a succeeded publish whose `env_set_revision` is the marker's revision.

The answer is the deployment's `url` and the project id. `apply` then asks `status`, which must show the planned digest before a record is written.

`package_site` tells the agent: get the Site's source credential with `create_source_repository_write_credential`, pass it to `site-workflow.mjs --project-id <id>` on standard input only, open the Site's source in `checkout`, replace its files (other than `.git`) with the files of `dir`, run the helper again with `commands: []` and `archivePath: <archive>`, and save the helper's final JSON as the result. The credential never enters the work order. With an account whose credential has `auth_mode: "work_proxy"` it holds no token at all; with a token, the token passes through the agent's context, as it does in the plugin's own workflow.

- `package_site` is listed under `write`, so the core allows it only in a `publish` during `apply`.
- Alternative: the adapter writes the archive itself and asks only for `save_site_version`. Rejected: `save_site_version` needs the commit at the head of the Site's source branch, and pushing it needs the credential the helper keeps out of the work order.
- Alternative: a non-agent helper program that holds the credential and runs the plugin's script. Left for later: it would need the plugin's own sign-in outside Codex.

### 6. Rows: the D1 table contract

A site's Worker that stores rows keeps them in one D1 table, by default `rows`:

| Column | Meaning |
| --- | --- |
| `collection` | The manifest's collection name |
| `id` | The row's id within the collection, unique with `collection` |
| `member_id` | The `oai-authenticated-user-id` header of the request that wrote the row |
| `member_name` | The decoded `oai-authenticated-user-full-name` header, or empty |
| `data` | The row's fields as a JSON object in text |
| `created_at`, `updated_at` | ISO 8601 times the Worker set |

The Worker must take `member_id` only from the header Sites adds for a signed-in visitor, never from the request body; that is what makes the author trustworthy. The adapter cannot check the Worker's code, so `docs/adapters.md` states the rule, and the private test Site's Worker follows it. The Worker should update a row in place (`ON CONFLICT DO UPDATE`) and cap each field's length.

`pull` checks the Site on its first page (decision 3), then asks `read_database_table_rows` with `limit: 25` and the offset from its cursor. It refuses the page when the result names another project, binding or table, another offset, holds more than 25 rows, lacks a column above, or when `model_projection` shows anything truncated or omitted: a shortened value would change a row. It keeps rows whose `collection` is the request's, and maps each to `{"id": <id>, "at": <created_at>, "author": {"id": <member_id>, "name": <member_name>}, "fields": <data>}`. `data` is read with the strict reader and must be an object of text, numbers, true, false or null. A row with an empty or malformed id or member, a repeated id, or such `data` is skipped with a note and makes the pull incomplete. The core keeps only declared fields and stamps the origin.

The cursor is `1` or `0` (whether every row so far was read) followed by the next offset. When `has_more` is true the next offset is the current one plus the rows returned, which must be more than zero; a `next_offset` the result gives must agree. Anything else is refused, so a result cannot loop the pull. An offset past 10,000, the plugin's limit, ends the pull with `complete: false`.

A `state` collection is replaced from a complete read, and pages read at different times can miss a row when another row is deleted between them. So a `state` pull says `complete: true` only when the whole table came back in one page; otherwise it notes why and the core leaves the collection unchanged. `append` collections use every page; a row missed this way is picked up by the next pull.

- Alternative: a read endpoint the Worker serves, such as `GET /api/sitesync/<collection>?cursor=`, with a stable order and a snapshot. Rejected for now, for the same reason as decision 4: the agent would need a signed-in browser or the service token.
- Alternative: a hash of the first page in the cursor, compared at the end. Rejected: a delete past the first page still goes unseen.
- Alternative: one table per collection. It would isolate collections, but each table still pages by offset; left for a later change with the Worker endpoint.

### 7. Reading results

- A result is one JSON object with nothing after it. When it is Codex's wrapper (`content`, `structuredContent`, `isError`, `_meta`), `isError` must be false and `structuredContent` is the result; the `content` text is ignored.
- Size limits: 256 KiB per result, 1 MiB for `list_sites`, 2 MiB for `read_database_table_rows` (Codex's wrapper repeats the page in its `content` text). The shared session checks the size before it prints a failed call's text.
- The strict reader refuses fractions, so a `REAL` column in the rows table, or a fraction in a result's metadata, stops the command with the reason.
- Text from a result is printed only after the SDK's `printable` and cut to the protocol's limit.
- A request that would need an eleventh round answers `ok:false`, since the core allows 10.

### 8. The allowlist

```json
"tools": {
  "read": ["list_sites", "list_site_versions", "get_environment_variables", "get_deployment_status", "read_database_table_rows"],
  "write": ["package_site", "update_environment_variables", "save_site_version", "deploy_site_version", "save_version_and_deploy_private"]
}
```

### 9. What the agent is trusted with

As for the Claude adapter: the checks catch an agent's mistakes, not an agent that sets out to lie. The `package_site` step is a script the agent runs, so the agent is also trusted to copy `dir` and push the commit the helper reports; the adapter's own read of the checkout catches a copy that differs. Rows pass through the agent's context, and the session that runs `package_site` has a shell and the source credential tool, so `docs/adapters.md` tells the user to run `plan` and `pull` in a session with only the read tools.

### 10. Review findings

Three reviewers read this design before it was built. The changes they led to:

- `SITESYNC_CHATGPT_PROJECT_ID` is required and the record must match it (all three).
- The unknown digest hashes what the Site shows instead of being a fixed value, so `from` still detects a change (all three).
- The adapter reads the checkout to check the pushed files and commit; the marker's revision must advance by one; a running deployment stops `status` (two).
- `state` collections need the table in one page; the next offset is computed when `next_offset` is null (two).
- Unknown audiences are refused; the session checks size before echoing a failure and caps rounds; larger page limit (one or two).

Not adopted: a host-side conditional save (the Sites tools have none; documented), a non-agent packaging helper (decision 5), one table per collection (decision 6), and verifying `archive_storage.content_hash` against the archive (the hash's algorithm is not documented).

## Risks / Trade-offs

- [The marker is a claim] → it is tied to the source commit and the deployment's environment revision (decision 4); a deliberate edit by a Site editor is not caught.
- [A rollback through the plugin to an older version] → the latest version's deployment still shows succeeded, so `status` keeps answering the marker. No Sites tool reports which deployment is live.
- [Two publishes at once] → both can pass the check against `from`; the Sites tools have no conditional save. Publish each Site from one place.
- [The packager may write files into the checkout] → the checkout check then refuses the publish before anything is saved. The live run was read-only, so the first real publish confirms the checkout layout.
- [A deploy call might keep the earlier environment revision] → the publish answers `ok:false` and no record is written; the next `plan` publishes again.
- [A `state` collection on a table larger than one page never updates from this copy] → the pull says so; a Worker read endpoint can lift this later.
- [A Site with more than 10,025 rows] → the pull ends incomplete.
- [A Codex result format changes] → the adapter answers `ok:false` with the reason; nothing is written.
