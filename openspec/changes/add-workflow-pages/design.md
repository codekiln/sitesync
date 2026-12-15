# Design

## Context

See proposal.md for why. What the code does today:

- `sitesync-pages` (`crates/sitesync-pages`) keeps its own git repository in `SITESYNC_PAGES_WORK`. `status` digests the site's folder on the Pages branch tip (`branch::status`), and `publish` writes a commit to that branch and pushes it without force (`branch::publish`). `pull` reads issues through `gh`. Its `describe` answers `"publish":"files"`.
- `plan` (`crates/sitesync-sdk/src/publish.rs`) computes each copy's build digest from `dist/<copy>/` at HEAD with `digest::digest_folder`, then asks the adapter for `status` and compares. `apply` refuses a stale plan, reads status before each step, sends `publish` with `dir`, `digest` and `from`, and writes a record only after status shows the planned digest.
- The core stops an adapter after 300 seconds unless `--adapter-timeout` says otherwise (`crates/sitesync-sdk/src/adapter.rs`).
- The core opens no network connection. An adapter may.

Facts about a repository whose Pages site a workflow deploys:

- `GET repos/O/R/pages` gives `build_type: workflow`, or 404 when Pages is off.
- `GET repos/O/R/deployments?environment=github-pages` lists deployments, newest first, each with `sha`, `ref`, `creator`. Each status has a `state`, a `creator` and a `log_url` naming the workflow run. Anyone with write access can create deployments and statuses through the API.
- `GET repos/O/R/pages/deployments/<sha>` gives Pages' own status of a deployment, such as `succeed` or `deployment_failed`. Only Pages sets it.
- `GET repos/O/R/environments/github-pages` gives the environment's deployment branch policy. The default policy lets only the default branch deploy.
- A run can save small files as an artifact; `gh run download` fetches and unpacks one. Artifacts expire, after 90 days by default.
- The live site may need a sign-in, so the adapter cannot fetch it.

## Goals / Non-Goals

**Goals:**

- `plan` shows no step for a workflow-deployed Pages copy once Pages serves a build with the planned digest.
- `apply` for that copy ends when the repository's workflow has deployed that build, and writes the record then.
- The digest in the record describes the files the workflow uploaded, not a build the workflow may or may not match.
- Branch mode behaves as before, byte for byte. The adapter protocol and the core do not change.

**Non-Goals:**

- Building, uploading or starting a deployment from sitesync in workflow mode. The workflow does all three.
- Deploying from any branch but the default branch.

## Decisions

### The workflow records each site's digest

The first draft had the core send `build: {commit, digest}` and the adapter answer `build.digest` when Pages served that commit. All three reviewers found that this let the record claim files nobody checked: a workflow that packages a stale cache or leaves a site out would still look current. The adapter now learns digests from the workflow itself.

The deploy workflow runs `sitesync-pages digests <site>=<folder> …` on the folders it uploads and saves the output as an artifact named `sitesync-digests`. The command uses `digest::digest_folder`, the function `plan` uses, so a digest from the workflow equals `plan`'s digest of identical files. `status` answers the digest the served run recorded. The protocol stays as it is: `live` is a digest of files, as for every adapter.

This replaces two questions in issue #70. "Which commit is served" becomes "which run is served". "Does a later commit leave the build unchanged" no longer needs an answer: a record commit, or a commit that skips the workflow through a path filter, changes nothing Pages serves, so the served digest stays the planned one and `plan` settles at once.

- Alternative: read the `github-pages` artifact and digest the site's folder in it. Rejected: it downloads every site's files for each status and needs the adapter to unpack a tar archive it must treat as hostile.
- Alternative: answer `build.digest` when the served commit is the plan's commit (the first draft). Rejected for the reason above.

### Status: the deployment Pages serves

`status` walks the 30 newest `github-pages` deployments and takes the newest whose newest status is `success`; a failed or running deployment leaves the last good one in place. `status` and `publish` use this one lookup, so a historical `success` cannot satisfy `publish` while `status` sees another release. No deployment at all gives `live: null`. Deployments but no success among 30 gives a digest no build has: `plan` lists a publish, which is safe. The adapter hashes a fixed tag to make that digest, as the ChatGPT adapter does (`crates/sitesync-chatgpt/src/site.rs`).

### Trusting a deployment

A deployment counts only when every check in the spec passes: creator and status creator `github-actions[bot]`, a run link of one exact form, a run of the named workflow file on the default branch for the same `sha` with conclusion `success`, and Pages' own status `succeed`. The adapter refuses outright a repository whose `github-pages` environment lets another branch deploy, because a workflow on any branch could otherwise deploy as `github-actions[bot]`. The workflow setting is required, not optional, because the run checks are what tie a deployment to reviewed code.

### Publish waits; it never dispatches

`publish` checks `dir` against `digest`, then polls the same lookup as `status` every 15 seconds until the served digest equals `digest`. It ends early with `ok:false` when the served digest moves to anything other than `from` or `digest`, when the run for the default branch's tip on GitHub failed with no rerun pending, or when that run is served with a different digest for the site. The last case catches a stale or different local build: the message names both digests.

Reviewers showed that dispatching from the adapter could deploy a commit the plan never covered, because a dispatch builds the branch's tip at that moment, and that two `apply` runs could dispatch twice. The repositories this mode is for deploy on every push to the default branch, so the adapter only waits. A person who needs a dispatch runs the workflow by hand and runs `apply` again.

### The wait and the core's time limit

The wait defaults to 240 seconds, under the core's 300-second adapter time limit, and may be set from 15 to 1800. A longer wait needs `--adapter-timeout`; `docs/adapters.md` says so. When the core stops the adapter, no record is written and the next `plan` lists the publish again. Each poll makes about four requests (deployments, one or two status lists, the Pages status), and the adapter caches a run's checks and digests by run id, so a poll every 15 seconds stays near 1,000 requests an hour. The adapter waits out a `403` or `429` answer's `Retry-After` within the same wait.

### Configuration

| Name | Meaning |
| --- | --- |
| `SITESYNC_PAGES_MODE` | `branch` (default) or `workflow`. |
| `SITESYNC_PAGES_WORKFLOW` | Workflow mode, required: the deploy workflow's file name, such as `pages.yml`. |
| `SITESYNC_PAGES_WAIT` | Workflow mode: seconds `publish` waits, 15 to 1800, default 240. |

`SITESYNC_PAGES_WORK` stays required, because `pull` reads issue form templates through the adapter's repository. `SITESYNC_PAGES_ROOT_SITE` and `SITESYNC_PAGES_URL` keep their meaning for the address. `SITESYNC_PAGES_BRANCH` is refused in workflow mode. The host id is `<owner>:<repo>:workflow:<site>`, so it differs from any branch-mode host id.

### Who approves a publish

In branch mode nothing reaches Pages until a person runs `apply` on a printed plan. In workflow mode a merge to the default branch deploys, so the approval is the pull request review of that merge, and `apply` only confirms and records what was deployed. `docs/adapters.md` states this. Whether that is acceptable for the project's invariant that a plan comes first is a question for the maintainer, asked on the pull request.

### The trust claim

The record's digest says: "a run of the named workflow on the default branch, whose deployment Pages reports as succeeded, recorded these files' digest for this site". It rests on three things the repository owns: the workflow file on the default branch is reviewed; the `github-pages` environment lets only the default branch deploy; and the workflow digests the same folders it uploads. A person who can push to the default branch can change the workflow and so change what it records; sitesync trusts them, as it trusts them with the records themselves.

## Review findings

Three reviewers read the first draft: a Fable model (through `claude -p --model claude-fable-5-2`), GPT (`codex exec -m gpt-6.2-sol`) and Gemini (`cursor-agent --model gemini-4-neon-high`).

| Finding | Reviewer | Resolution |
| --- | --- | --- |
| A commit match certifies files nobody checked; a stale cache or a missing site looks current. | GPT (critical), Gemini (stale `dist`), Fable (workflow skips the core's checks) | The workflow records digests of what it uploads; `status` answers those. The `build` key is gone. |
| Deployment metadata and status links can be forged by anyone with write access or by a workflow on another branch. | Fable, Gemini (critical), GPT (critical) | Status creator checked too; exact run link form; run's path, branch, sha, event and conclusion checked; Pages' own deployment status required; environment branch policy required; workflow setting required. |
| The placeholder digest and the `from` check contradicted the "already deployed" case and hid a release made between plan and apply. | Fable, Gemini, GPT | Real digests remove the placeholder; "already deployed" is checked first; any other served digest stops `publish`. |
| Dispatch could deploy a commit the plan never covered, and two applies could dispatch twice. | Fable, Gemini, GPT | Dispatch removed. |
| A record commit or a path-filtered push may never settle. | Fable, Gemini | Content digests settle without a new deployment. |
| A superseded or failed run made `publish` wait until the timeout. | Fable, GPT | `publish` stops early on a foreign digest, a failed tip run with no rerun, or a served tip run with a different digest. |
| `status` and `publish` could select different releases; an inconclusive scan looked like an empty site. | GPT | One shared lookup; `live: null` only when no deployment exists. |
| The 600-second wait outlived the core's 300-second time limit; polling could hit rate limits. | Gemini, GPT | Default 240; docs say to raise `--adapter-timeout`; cached run lookups and `Retry-After`. |
| `host_id` and the address were undefined in workflow mode; ignored settings hid mistakes. | Gemini, Fable, GPT | `host_id` defined; `ROOT_SITE` and `URL` kept; `BRANCH` refused. |
| `describe` accepted a bad configuration, so `check --adapters` could not report it. | Gemini | `describe` checks the settings offline. |
| A deleted copy may never come back when Pages is off. | GPT | Pages off gives `live: null`, and `publish` refuses with the setting to change; restoring needs a person. |
| The printed plan no longer gates publication. | Fable, GPT | Stated in the docs; asked of the maintainer on the pull request. |

## Risks / Trade-offs

- [A person who can push to the default branch changes the workflow to record false digests] → Accepted; the same person can change records directly. The pull request review is the check.
- [The `sitesync-digests` artifact expires] → `status` answers unknown and says to run the workflow again; the owner can raise the artifact's `retention-days`.
- [The workflow's build differs from the local build] → `publish` fails naming both digests; the owner builds the same way locally or uses the workflow's output.
- [A rerun of the same commit deploys a different build] → The run linked from the served deployment's status is the one whose digests count.
- [The wait holds `apply` for minutes] → Bounded; a timeout leaves no record.

## Migration Plan

Additive. Branch mode is the default and unchanged; an adapters file without `SITESYNC_PAGES_MODE` behaves as before. A repository moving to workflow mode adds two steps to its deploy workflow, the `digests` command and an artifact upload, and sets the two settings. Rollback is reverting the change.
