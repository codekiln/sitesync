# Proposal

## Why

A ChatGPT Site is a Worker with a D1 database, and it can be published and read only through the Sites plugin's tools in a Codex session. A site's `chatgpt` copy cannot be planned, published or pulled yet. The Claude artifact adapter showed how an adapter works through the agent step; this change adds the same for ChatGPT Sites and moves the parts both adapters share into one small crate.

## What Changes

- A new program, `sitesync-chatgpt`, in its own workspace crate. It opens no network connection and starts no program: it answers `describe` with `agent: true`, and every other request with Sites plugin tool calls for a Codex session, then turns the saved results into the protocol answer.
  - Every request needs the Site's project id in the adapters file, `SITESYNC_CHATGPT_PROJECT_ID`, and checks with `list_sites` that the user owns that Site and that it has the configured title. A record in git cannot choose another Site.
  - `status` reads the Site's latest saved version, its environment variables and that version's deployment. The build digest is a marker the adapter keeps in the Site's environment variable `SITESYNC_DIGEST`, next to `SITESYNC_COMMIT`, the source commit it belongs to. The digest counts only when the latest version has that commit and its deployment succeeded with that environment; otherwise `status` answers a digest no build has, computed from what the Site shows, so `plan` publishes and a change after `plan` is still noticed.
  - `publish` reads the Site again and refuses when it does not show the plan's `from`. It then asks the agent to package the staged folder with the Sites plugin's own source helper (`package_site`, a step the agent runs, not a plugin tool), checks the checkout the helper pushed, saves that version, sets the marker, deploys the version with the call that matches the Site's audience, and follows the deployment until it ends. It never changes who can see the Site, and never creates a Site.
  - `pull` reads the Site's D1 table `rows` 25 rows at a time with `read_database_table_rows`, keeps the rows of the requested collection, and stamps each with the member id the Site's Worker stored. A page the plugin shortened is refused. A `state` collection is replaced only when the whole table fits one page.
- A documented contract between a site's Worker and the adapter: the `rows` table's columns, and that the Worker takes a row's member id only from the sign-in headers Sites adds.
- A new library crate, `sitesync-agent-step`, holding what the Claude and ChatGPT adapters share: reading a request strictly, walking its rounds and checking each round's calls, size limits per tool, and finding the JSON object a saved result starts with. `sitesync-claude` uses it; its behavior does not change.
- Docs: setting up the ChatGPT Sites adapter in `docs/adapters.md`, the architecture page and the README.

## Capabilities

### New Capabilities

- `chatgpt-adapter`: how the ChatGPT Sites adapter finds a Site, reports which build it serves, publishes conditionally through a Codex session, and reads reader rows from the Site's D1 database.

### Modified Capabilities

- `repository-conventions`: the allowed dependency tree adds the workspace's new crates, `sitesync-agent-step` and `sitesync-chatgpt`.

## Impact

- New crates `crates/sitesync-agent-step` and `crates/sitesync-chatgpt`, which use `sitesync-sdk` and the standard library alone.
- `crates/sitesync-claude` moves its request, round and result-reading code to `sitesync-agent-step`.
- `mise run deps:check` allows the two crates.
- No change to the core, the protocol or the browser module. The browser module's storage backend for a ChatGPT Site, and creating a Site, are left for later.
