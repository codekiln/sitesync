# Proposal

## Why

Today only the maintainer can publish the demos to every host and check that sitesync works against real accounts, and doing either takes knowledge of the code: hand-edited pages, a hand-written adapters file, and agent steps run by hand. A person with a fork should be able to put the demos in their own accounts and run the live tests there with one command per step, and a fork's history must never hold the ids of anyone's private copies.

## What Changes

- A new program, `sitesync-live`, in its own workspace crate, that drives sitesync against the person's own accounts. It is not part of the core: it may start `git` and `gh`, read the clock for its report, and read the person's configuration. It uses the SDK for every check the core makes. Its commands, each behind a mise task:
  - `adapters:init` writes or extends the person's adapters file outside the repository, asking which hosts to set up. It installs the adapters it needs to `~/.local/bin` and never changes an entry that already exists.
  - `demo:deploy` builds each demo for every copy the person has an adapter for, then plans and applies each. Records, plans, work orders and the publish stage go to a state folder outside the repository, so no id of the person's copies is ever written inside the checkout. A person who wants Pages records committed in the fork publishes Pages through CI instead.
  - `live:test` deploys a throwaway copy of a small test site to each configured host, writes one row per collection the copy can write, pulls the rows back, checks each arrived once with the right origin, checks that `plan` and a second `pull` find nothing to do, removes what it created, and prints a report that names each host and holds no id.
  - `live:resume` continues a deploy or a live run after the agent's calls.
  - `live:teardown` removes what an earlier run created, for a run that stopped part way.
- Every id of a private copy that a deploy or a live run sees, such as an artifact slug, a Site's project id or their addresses, is added to the live-id list of #44 before anything else that holds it is written.
- Harness orders: for the rows the test writes on a Claude artifact or a ChatGPT Site, and for removing the throwaway artifact, `sitesync-live` writes a work order in the core's format, with its own fixed list of tools. The adapter protocol gains no request, and no adapter's tool list grows.
- A shipped agent skill, `sitesync-agent-step`, for Claude Code and Codex, generated from `.rulesync/skills/`. It makes a work order's calls exactly, saves each raw result, resumes, and repeats until the command ends. It refuses a tool outside its fixed list and stops rather than interpret anything.
- Core: `plan`, `apply`, `pull`, `check` and `resume` take `--state DIR`, a folder outside the working tree that holds the site's records, plans, work orders and stage in place of `SITE/records/` and `SITE/.sitesync/`. A work order names the program that resumes it, so `sitesync resume` refuses a harness order and `sitesync-live resume` refuses a core order. A new read-only command, `sitesync order show ORDER`, prints an order's calls as JSON for the skill.
- The Pages workflow publishes only in the upstream repository, or in a fork that sets the repository variable `SITESYNC_PAGES_CI` to `true`, so a fork does not commit records by surprise.
- The demos' build takes the issue form address and the copy name as inputs, so `demo:deploy` needs no hand edits to the pages, and writes `dist/claude/` and `dist/chatgpt/` as well as `dist/pages/`.
- A small test site shipped in `crates/sitesync-live/testsite/`, with one `append` and one `state` collection, and a plain JavaScript Worker with the `rows` table for its ChatGPT copy, which runs on a test Site the person creates once.
- A form template for the test site, `.github/ISSUE_TEMPLATE/live-test-note.yml`, so a fork's Pages copy of the test site can take a row.
- Docs: `docs/make-your-own-copy.md` becomes the step-by-step guide; `docs/adapters.md`, `docs/architecture.md` and the README point to it.

## Capabilities

### New Capabilities

- `live-harness`: how `live:test` creates throwaway copies in the person's accounts, writes rows to them, checks the round trip, removes what it created, keeps every id out of the repository, and reports.
- `agent-skill`: the shipped skill that carries out work orders exactly, resumes, and refuses tools outside its list.

### Modified Capabilities

- `demo-deploy`: a person deploys the demos to their own copies with `adapters:init` and `demo:deploy`, with all state outside the repository; the Pages workflow runs in a fork only when the fork opts in; the build takes the forms address and copy name as inputs.
- `copy-publish`: records, plans, work orders and the stage may live in a state folder outside the working tree, given with `--state`.
- `adapter-protocol`: a work order names the program that resumes it, and `sitesync order show` prints its calls.
- `repository-conventions`: the allowed dependency tree adds `sitesync-live`.

## Impact

- New crate `crates/sitesync-live`, using `sitesync-sdk`, `sitesync-pages` (for reading issue form templates) and the standard library alone.
- `crates/sitesync-sdk`: the state folder option, and the order's resuming program, state folder and default branch.
- `crates/sitesync`: the `--state` flag and `sitesync order show`.
- A new configuration file, `~/.config/sitesync/live.json`, for the harness's settings, such as the ChatGPT test Site's project id.
- New mise tasks `adapters:init`, `demo:deploy`, `live:test`, `live:resume`, `live:teardown`; `site:build` changes. CI runs none of the live tasks.
- `.github/workflows/pages.yml`, a new issue form template, `.rulesync/skills/sitesync-agent-step/` and its generated copies.
- Depends on #44 for the live-id list's format and its pre-commit guard, and on #6 for the ChatGPT adapter. Both can land first or after; the parts that need them are marked in `tasks.md`.
