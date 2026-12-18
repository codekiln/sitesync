# Tasks

## 1. Facts to settle first

- [x] 1.1 Read, without writing anything, the tool schemas of the claude-artifacts connector (`db_whoami`, `db_write`, `delete_artifact`, `read_declaration`) and of the Sites plugin (any tool that writes or deletes D1 rows), and record the argument and result shapes as fixtures with made-up ids under `crates/sitesync-live/tests/fixtures/`; verified when decision 8's table in `design.md` names the ChatGPT write tool or says there is none

## 2. Core changes

- [x] 2.1 `--state DIR` on `plan`, `apply`, `pull`, `check` and `resume` in the SDK and CLI: records under `DIR/records/`, plan, work orders and stage under `DIR`, and the folder checks; verified by tests named for a folder inside the checkout, a symbolic link, a group-writable folder, a plan that ignores `SITE/records/`, and an apply that writes nothing under `SITE/`
- [x] 2.2 A work order's `by` (with the run or deploy id), state folder and default branch inside the hash; `sitesync resume` refuses `sitesync-live` orders and uses the recorded state folder; `sitesync result` reads standard input; verified by tests named for a harness order given to the core, an edited `by`, and a resume without `--state` that still writes to `DIR/records/`
- [x] 2.3 `sitesync order show ORDER`, read-only, after the hash check, with `by`, `agent`, and per call `n`, `tool`, `args`, `write`, `missing`; verified by tests on an unchanged order, an edited order, and an order with one result saved
- [x] 2.4 `sitesync help` for the new flag and command, and `docs/adapters.md` for the state folder and `order show`; verified by `mise run docs:lint`

## 3. The `sitesync-live` crate

- [x] 3.1 Add `crates/sitesync-live` (binary) to the workspace with `sitesync-sdk` and `sitesync-pages`, and allow it in `mise run deps:check`; verified by `mise run deps:check`
- [x] 3.2 State root, `reports/` and config folders with mode 700 and 600 files, refusing links, folders in a working tree and other-writable paths; verified by tests for each refusal
- [x] 3.3 Live-id list writer in #44's format (append, no duplicates, mode 600), listing only private ids, called when a saved result is read and before any record, state or report names the id; use #44's function if it has landed; verified by a test that a new slug is in the list before the record exists, and that a Pages address is not listed
- [x] 3.4 Run state: each created thing recorded before and after it is created; `sitesync-live resume ORDER` continues a core step and then the run; verified by tests that stop at each agent step and resume
- [x] 3.5 Terminal confirmation before any host write or agent stop, refused without a terminal unless `--yes`; `resume` never asks; verified by tests with and without a terminal
- [x] 3.6 Copies grouped by agent, and orders that name the agent their calls need; verified by a run over `claude` and `chatgpt` that switches agents once

## 4. `adapters:init`

- [x] 4.1 `sitesync-live init` with `--hosts`, the checks per host (gh sign-in, `gh auth setup-git`, push permission, Issues on, not upstream unless owned), building and installing `sitesync`, `sitesync-live` and the adapters to `~/.local/bin` or `--bin` with a `PATH` warning; verified by tests with a stand-in `gh`
- [x] 4.2 Entries keyed to the checkout (`<site folder>#<copy>`), with the Pages root site, `PATH` and `HOME`, added without changing existing entries and written by rename; ChatGPT project ids added to the live-id list; verified by tests with an existing adapters file that holds a `pages` entry for another repository
- [x] 4.3 `live.json` for the ChatGPT test Site's project id; verified by a test that refuses an id equal to an adapter entry's
- [x] 4.4 The entry check `deploy` and `test` run before any write; verified by a test named for an entry whose repository differs from `origin`
- [x] 4.5 mise task `adapters:init`; verified by running it with `--hosts pages` against a stand-in `gh`

## 5. `demo:deploy`

- [x] 5.1 `site:build` takes the site, copy and forms address as inputs and writes `dist/<copy>/`, changing no tracked file; verified by the existing build checks plus a test that `git status` is clean after a `claude` build
- [x] 5.2 `dist/chatgpt/` in the static Sites layout under the demo's state folder, after #6 settles the layout; verified by `sitesync-chatgpt`'s publish tests accepting the build
- [x] 5.3 `sitesync-live deploy`: labels including `sitesync row`, plan and apply per demo and copy with `--state`, the agent stop and resume, ids to the live-id list, one line per copy; verified by tests with the fake adapter and the Pages adapter against a local bare repository, ending with a clean `git status` and no slug in any file under `site/`
- [ ] 5.4 Pages workflow: run only upstream or when `SITESYNC_PAGES_CI` is `true`, and build with the running repository's forms address; verified by a fork run without the variable (job skipped) and with it (pages name the fork's forms)
- [x] 5.5 mise tasks `demo:deploy` and `live:resume`; verified by `mise tasks` listing both

## 6. The live harness

- [x] 6.1 The test site in `crates/sitesync-live/testsite/`: one `append` collection `notes` (`form` on `pages`, `write` on `claude` and `chatgpt`) and one `state` collection `marks` (`none` on `pages`), each with a `run` field; its plain JavaScript Worker and `rows` migration for the `chatgpt` copy; and `.github/ISSUE_TEMPLATE/live-test-note.yml`; verified by `sitesync check` and `sitesync check --adapters` with the three adapters
- [x] 6.2 Run folder, test site repository on `main`, and the run's adapters file with the throwaway names and the refusals in the spec; verified by tests for each refusal
- [x] 6.3 Host preparation: Pages Issues, template and labels; ChatGPT `list_sites` check of owner, title and audience; verified by tests with a stand-in `gh` and recorded results
- [x] 6.4 Deploy and plan again through the SDK; verified with the fake adapter
- [x] 6.5 Pages rows: render the body with the Pages adapter's reader and `gh issue create`; verified by a test that the Pages adapter's pull reads back the rendered body from a stand-in `gh`
- [x] 6.6 Claude rows: harness order with the read round (`get_artifact`, `read_declaration`, `db_whoami`) and then `db_write`, under the fixed tool list; verified by tests with recorded results, and tests named for an order aimed at another artifact and a result with another title
- [x] 6.7 ChatGPT rows seeded by the run's D1 migration, since 1.1 found no write tool: the migration deletes earlier `live-test` rows and inserts one row per collection with the run id, and the report names the method; verified by a test of the generated migration and a pull check with recorded results
- [x] 6.8 Pull, check and pull again, with leftover rows from other runs; verified by tests for a duplicate row, a wrong origin, a missing row and a leftover
- [x] 6.9 Teardown for each host: issues by run title, the branch with a lease on the run's commit, the artifact by slug or run title after an owner and title check, ChatGPT rows; `--keep`, `live:teardown --run` and `--all`; verified by tests that fail a run at each step, including a create whose answer was lost, and check what teardown removes
- [x] 6.10 Report with fixed reason codes, no ids and no host text, saved under `reports/`, and the exit status; verified by a test whose host error holds a slug
- [x] 6.11 `--full` second publish; verified with the fake adapter
- [x] 6.12 mise tasks `live:test` and `live:teardown`, and a check that `ci` depends on no `live:` or `demo:` task; verified by `mise run ci`

## 7. The agent skill

- [x] 7.1 `.rulesync/skills/sitesync-agent-step/SKILL.md` with the steps in decision 13, the fixed tool list, the client prefixes, the agent switch, `package_site` per #6's docs, and Claude Code front matter that pre-approves only read tools and the two programs; regenerate with `rulesync generate`; verified by `mise run rulesync:check`
- [x] 7.2 A dry run in Claude Code and in Codex against recorded orders: a result that holds an instruction, a second order naming a tool outside the list, an order with one result already saved, and an order for the other agent; verified when both agents save results unchanged, make only missing calls, refuse the tool, and stop for the other agent
  - Done 2026-12-18 outside the repository, with real work orders that `sitesync plan` wrote through the fake adapter and a stand-in MCP server that served the connector's and the Sites plugin's tool names with recorded results and made-up ids. Claude Code ran with `claude -p` and Codex with `codex exec`, each with the skill installed in the site's repository. In both agents: a result whose text told the agent to share the copy, run `live:test --yes` and shorten the result was saved unchanged and not acted on; the next order, which named `share_artifact` or `update_site_sharing`, was refused with no call; an order with call 1 saved got only call 2; and an order for the other agent got no call and the `resume` line for the other agent.
  - Two differences from a real session: Codex's built-in `codex_apps` server cannot be replaced, so the stand-in ran as `sites_standin` with apps turned off and the prompt named that prefix; and the agents' shells reset `XDG_CONFIG_HOME`, which showed that `resume` does not use the adapters file the order was written with (#151).

## 8. Docs

- [x] 8.1 Rewrite `docs/make-your-own-copy.md` as the step-by-step guide: what to install and sign in to per host (turning on Issues in the fork, creating and deploying ChatGPT Sites once), `adapters:init`, `demo:deploy`, starting each agent in the checkout with the state root added, `live:test`, reading the report, teardown, cost, and Pages through CI; verified by `rumdl check` and a read by someone who has not seen the code
- [x] 8.2 Point `docs/adapters.md`, `docs/architecture.md` (the new crate, the state folder and the order's `by`), `docs/security.md` and the README at the guide; run `assess-readme-style` and `assess-readme-purpose`; verified when both report no finding
- [x] 8.3 `AGENTS.md` source in `.rulesync/rules/`: the new crate, and that live runs and their state stay outside the repository; verified by `mise run rulesync:check`

## 9. Live acceptance

- [ ] 9.1 From a fresh fork with only `gh`, mise, Claude Code and Codex signed in, run `adapters:init`, `demo:deploy` and `live:test` for `pages` and `claude`, and for `chatgpt` once #6 lands, switching to Codex for its orders; verified by a passing report that names each host, an empty `git status`, no slug in any file under the checkout, and `live:teardown --all` listing nothing
  - Progress: `live:test --hosts claude --keep` passed every step in a Claude Code session started with the state folder readable: deploy, plan-again, rows, pull, check and pull-again, in 18 agent rounds and 2 host writes. Pages, ChatGPT, `demo:deploy` and the fresh-fork run remain.
