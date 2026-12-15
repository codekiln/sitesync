# Design

## Context

See proposal.md for why. What the code does today:

- `sitesync-pages` (`crates/sitesync-pages`) keeps its own git repository in `SITESYNC_PAGES_WORK`. `status` digests the site's folder on the Pages branch tip (`branch::status`), and `publish` writes a commit to that branch and pushes it without force (`branch::publish`). `pull` reads issues through `gh`. Its `describe` answers `"publish":"files"`.
- `plan` (`crates/sitesync-sdk/src/publish.rs`) computes each copy's build digest from `dist/<copy>/` at HEAD with `digest::digest_folder`, then asks the adapter for `status` and compares. `apply` refuses a stale plan, reads status before each step, sends `publish` with `dir`, `digest` and `from`, and writes a record only after status shows the planned digest.
- The core stops an adapter after 300 seconds unless `--adapter-timeout` says otherwise (`crates/sitesync-sdk/src/adapter.rs`).
- The core opens no network connection. An adapter may.

Facts about a repository whose Pages site a workflow deploys:

- `GET repos/O/R/pages` gives `build_type: workflow`, or 404 when Pages is off.
- `GET repos/O/R/deployments?environment=github-pages` lists deployments, newest first, each with `sha`, `ref`, `created_at` and `creator`. Each status has a `state`, a `creator` and a `log_url` naming the workflow run's job, as `https://github.com/O/R/actions/runs/<run>/job/<job>`. A read-only check of a real repository that deploys Pages from a workflow found the creator of the deployments and of all their statuses to be the person whose push started the workflow, not `github-actions[bot]`. Anyone with write access can create deployments and statuses through the API, with any `sha`, `state` and `log_url`, but cannot set `created_at`.
- `GET repos/O/R/actions/runs/<run>` gives a run's `path`, `head_branch`, `head_sha`, `event`, `conclusion`, `run_attempt`, `run_started_at` and `updated_at`. Only GitHub Actions creates runs and nobody can edit these fields, but re-running a run, which anyone with write access can do, starts a new attempt with the same run id and moves `run_attempt`, `run_started_at`, `updated_at` and `conclusion`.
- `GET repos/O/R/actions/workflows/<file>/runs?branch=<b>` lists runs newest created first; a re-run keeps its place in that order.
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

The deploy workflow runs `sitesync-pages digests <site>=<folder> …` on the folders it uploads and saves the output as an artifact named `sitesync-digests-<attempt>`, after the run attempt that made it, so a re-run's digests never mix with an earlier attempt's. The command uses `digest::digest_folder`, the function `plan` uses, so a digest from the workflow equals `plan`'s digest of identical files. `status` answers the digest the served run recorded. The protocol stays as it is: `live` is a digest of files, as for every adapter.

This replaces two questions in issue #70. "Which commit is served" becomes "which run is served". "Does a later commit leave the build unchanged" no longer needs an answer: a record commit, or a commit that skips the workflow through a path filter, changes nothing Pages serves, so the served digest stays the planned one and `plan` settles at once.

- Alternative: read the `github-pages` artifact and digest the site's folder in it. Rejected: it downloads every site's files for each status and needs the adapter to unpack a tar archive it must treat as hostile.
- Alternative: answer `build.digest` when the served commit is the plan's commit (the first draft). Rejected for the reason above.

### Status: the deployment Pages serves

`status` walks the 30 newest `github-pages` deployments and takes the newest whose newest status is `success`; a failed or running deployment leaves the last good one in place. `status` and `publish` use this one lookup, so a historical `success` cannot satisfy `publish` while `status` sees another release. No deployment at all gives `live: null`. Deployments but no success among 30 gives a digest no build has: `plan` lists a publish, which is safe. The adapter hashes a fixed tag to make that digest, as the ChatGPT adapter does (`crates/sitesync-chatgpt/src/site.rs`).

### Trusting a deployment

Who created a deployment proves nothing: GitHub attributes Pages deployments and their statuses to the person whose push started the workflow, and a person with write access can create the same through the API. Trust rests instead on records a person cannot write through the deployments API. The served deployment counts only when all of these hold, checked again on every look:

1. Its `sha` is 40 hexadecimal characters.
2. Its `success` status's `log_url` is `https://github.com/<owner>/<repo>/actions/runs/<digits>`, optionally followed by `/job/<digits>` and nothing else. The run id comes from it.
3. The run passes the run checks: `path` is `.github/workflows/<SITESYNC_PAGES_WORKFLOW>`, alone or followed by `@<default>` or `@refs/heads/<default>`; `head_branch` is the default branch; `head_sha` is the deployment's `sha`; `event` is `push` or `workflow_dispatch`; and the run completed with `success`.
4. Both the deployment's `created_at` and its `success` status's `created_at` lie within the latest attempt of the run, from `run_started_at` to `updated_at`, each a time of the form `YYYY-MM-DDTHH:MM:SSZ`.
5. Among the 100 newest runs of the workflow on the default branch, the run is the newest completed, successful `push` or `workflow_dispatch` run, and no other run has an attempt after the first that started later than it.
6. Pages' own status of the deployment, `GET repos/O/R/pages/deployments/<sha>`, is `succeed`.

The digests then come from that attempt's artifact, `sitesync-digests-<run_attempt>`.

The adapter also refuses outright a repository whose `github-pages` environment lets another branch or a tag deploy, so a workflow job on another branch cannot deploy Pages, and one with a tag named like the default branch, because a run for that tag reports the same `head_branch`. The workflow setting is required, because the run checks are what tie a deployment to reviewed code.

#### What a person with write access can still forge

Through the API such a person can create a deployment for any commit with any statuses and any `log_url`, add a `failure` or `inactive` status to a real deployment and then delete it, re-run any run, and delete a run's artifacts. They cannot create a run, change a run's fields other than by re-running it, set the `created_at` of a deployment or status, write Pages' own deployment status, or upload an artifact outside a run.

- **Replaying an older run.** A hand-made deployment, or a fresh `success` status on a real older deployment, that links a genuine older run for the same `sha` is created after that run's latest attempt ended, so check 4 fails. That run is also not the newest successful one, so check 5 fails. `status` answers unknown and `plan` lists a publish.
- **Re-running an older run.** Re-running an older run R1 after the newest run R2 deploys R1's build. Hiding that deployment, by a `failure` status or by marking it inactive and deleting it, lets the walk reach R2's deployment. R2's own `success` status was set during R2, so check 4 passes, but check 5 sees R1's later attempt and answers unknown. Re-running R2 itself starts a new attempt of R2: its earlier deployment falls outside the new attempt's times until the new attempt deploys, and the digests come from the new attempt's artifact.
- **Linking the newest run.** A hand-made deployment linking the newest successful run passes only when both it and its status were made during that run's latest attempt. It then names the build that attempt deployed anyway: the attempt succeeded, so its deploy job succeeded, and Pages reports that commit's deployment as succeeded. The answer is true.
- **Hiding another deployer.** If another workflow on the default branch also deploys Pages, a person can hide its deployment and the walk can reach the newest run of the named workflow, whose answer passes every check while Pages serves the other build. Check 6 does not catch this when both share a commit, because Pages' status is per commit. `docs/adapters.md` tells the owner to let only the named workflow deploy Pages.
- **Re-running a run older than the newest 100.** Check 5 reads only the 100 newest runs, so a re-run of an older run is not seen. With hiding, `status` can answer the newest run's digests while Pages serves the re-run's build. This needs write access, a deliberate re-run of an old run, and hiding its deployment.
- **Deleting the digests artifact, or creating junk deployments.** `status` answers unknown; no false answer results.

A trusted answer is therefore the digests that the latest attempt of the newest successful run of the named workflow recorded, for a deployment made during that attempt and confirmed by Pages. It is true when that workflow is the only one that deploys Pages, deploys on every successful run, and runs one deployment at a time through a `concurrency` group, so that deployments finish in the order they start.

Honest cases that give unknown rather than a wrong answer: re-running an older run after a newer one, a run whose deploy job is skipped while the run succeeds, a run that deploys and then fails in a later job, a run started by `schedule` or another event, and a newer successful run that has not deployed yet. Each settles with the next successful deployment.

### Publish waits; it never dispatches

`publish` checks `dir` against `digest`, then polls the same lookup as `status` every 15 seconds until the served digest equals `digest`. It ends early with `ok:false` when the served digest moves to anything other than `from` or `digest`, when the run for the default branch's tip on GitHub failed with no rerun pending, or when that run is served with a different digest for the site. The last case catches a stale or different local build: the message names both digests.

Reviewers showed that dispatching from the adapter could deploy a commit the plan never covered, because a dispatch builds the branch's tip at that moment, and that two `apply` runs could dispatch twice. The repositories this mode is for deploy on every push to the default branch, so the adapter only waits. A person who needs a dispatch runs the workflow by hand and runs `apply` again.

### The wait and the core's time limit

The wait defaults to 240 seconds, under the core's 300-second adapter time limit, and may be set from 15 to 1800. A longer wait needs `--adapter-timeout`; `docs/adapters.md` says so. When the core stops the adapter, no record is written and the next `plan` lists the publish again. Each poll makes about seven requests (deployments, one or two status lists, the run, the workflow's runs, the Pages status, and the default branch's tip and its run). The adapter reads the run and the Pages status again on every poll, so a new attempt is never hidden behind an earlier answer, and keeps only each attempt's digests file. A poll every 15 seconds stays under 1,700 requests an hour, within GitHub's 5,000. The adapter waits out a `403` or `429` answer's `Retry-After` within the same wait.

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

The record's digest says: "the newest successful run of the named workflow on the default branch made the deployment Pages serves, Pages reports it as succeeded, and that run recorded these files' digest for this site". It rests on five things the repository owns: the workflow file on the default branch is reviewed; the `github-pages` environment lets only the default branch deploy; no other workflow deploys Pages; the workflow runs one deployment at a time; and the workflow digests the same folders it uploads. A person who can push to the default branch can change the workflow and so change what it records; sitesync trusts them, as it trusts them with the records themselves.

## Review findings

Three reviewers read the first draft, and Fable and GPT read the revised trust section after the live check: a Fable model (through `claude -p --model claude-fable-5-2`), GPT (`codex exec -m gpt-6.2-sol`) and Gemini (`cursor-agent --model gemini-4-neon-high`).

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
| Re-running an older run after the newest one, then hiding its deployment and adding a fresh `success` status to the newest run's deployment, made `status` and `publish` answer the wrong build with one deployer. | Fable (major), GPT (critical) | The status's `created_at` must also lie within the run's latest attempt; a later attempt of any other run among the 100 newest makes the answer unknown. The remaining case, a re-run older than 100 runs, is in Risks. |
| `run_started_at` and `updated_at` move on a re-run, so the time window follows the latest attempt; the design said run fields never change. | Fable, GPT | Context corrected; the checks use the latest attempt on purpose. |
| The digests artifact was not tied to the attempt that deployed, and the run, artifact and Pages caches could go stale during a wait. | Fable, GPT | The artifact is named `sitesync-digests-<attempt>`; the run and Pages status are read on every poll; digests are cached by run and attempt. |
| Deployment creation order is not serving order without a `concurrency` group. | Fable, GPT | `docs/adapters.md` requires a `concurrency` group. |
| A run for a tag named like the default branch reports that name as `head_branch`. | Fable | The adapter refuses a repository with such a tag. |
| A run's `path` can carry the ref, as `<path>@<ref>`. | GPT | `@<default>` and `@refs/heads/<default>` accepted, nothing else. |
| Honest cases rejected: `schedule` runs, ten newer runs of other events hiding the push run, "protected branches" policy. | Fable | The runs list reads 100 runs with no server-side filter; the rest are listed in "Trusting a deployment" and the docs. |
| The environment policy does not stop deployments made through the REST API; fetching the served site would settle which build is live. | GPT, Fable | The design already treats REST deployments as forgeable. Fetching the site is out of scope, because the site may need a sign-in; the remaining risk is stated. |
| A read-only check of a real repository: deployments and statuses are created by the person who pushed, not `github-actions[bot]`, and `log_url` ends in `/job/<id>`. The creator check rejected every real deployment. | Implementation, live read | Creator checks dropped; `/job/<digits>` accepted; trust rests on the run, the creation times within the run, the newest successful run, and Pages' own status. |

## Risks / Trade-offs

- [A person who can push to the default branch changes the workflow to record false digests] → Accepted; the same person can change records directly. The pull request review is the check.
- [The `sitesync-digests-<attempt>` artifact expires] → `status` answers unknown and says to run the workflow again; the owner can raise the artifact's `retention-days`.
- [The workflow's build differs from the local build] → `publish` fails naming both digests; the owner builds the same way locally or uses the workflow's output.
- [A rerun of the same commit deploys a different build] → The run linked from the served deployment's status is the one whose digests count.
- [A person with write access hides a deployment by another deployer, or a re-run of a run older than the newest 100] → `status` can answer the named workflow's newest digests while Pages serves another build. Accepted, with the docs telling the owner to let only the named workflow deploy Pages; see "What a person with write access can still forge". Closing it fully needs a record of the current Pages deployment that GitHub does not offer, or fetching the live site, which a site behind a sign-in does not allow.
- [The wait holds `apply` for minutes] → Bounded; a timeout leaves no record.

## Migration Plan

Additive. Branch mode is the default and unchanged; an adapters file without `SITESYNC_PAGES_MODE` behaves as before. A repository moving to workflow mode adds two steps to its deploy workflow, the `digests` command and an artifact upload, and sets the two settings. Rollback is reverting the change.
