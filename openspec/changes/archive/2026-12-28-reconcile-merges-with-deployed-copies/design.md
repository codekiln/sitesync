# Design

## Context

proposal.md gives the reasons for the change. These facts shape the design:

- `plan` asks each copy's adapter which digest the host shows and lists a `publish` step when it differs from the build, or a `record` step when the host shows the build and the record is missing or stale. A record is stale by its digest, address and host id, never by its commit, so a merge that does not change a copy's build plans nothing for it.
- `apply` refuses a plan whose commit is not `HEAD`, a checkout with changes outside `records/` and `.sitesync/`, and a `HEAD` that is not the tip of the default branch. It asks the host for status before it publishes, so a copy that already shows the build is not published twice, and it writes a record only after the host shows the planned digest. It leaves the record uncommitted.
- Without `--state`, records live in `SITE/records/` and are committed; plans live in `SITE/.sitesync/`. The Pages workflow already plans and applies one copy at a time, commits each record as `🍱 chore(site): record the Pages copy of SITE`, and pushes to `main` without force.
- `docs/examples/data-sync.sh` is the model for an unattended script: a lock folder in the state folder, a refusal of uncommitted changes, settings from the environment, pushes without force, and a test that runs it against the fake adapter, a bare repository and a `gh` stand-in.
- The fake adapter answers from scripted rules. It cannot yet remember what a `publish` sent and report it from `status`, which a test of several merges in a row needs.
- The core opens no network connection and never reads the clock. A script may.

## Goals / Non-Goals

**Goals:**

- One command an operator runs from cron, launchd or a CI job after a merge, which leaves each copy showing the default branch's head or says why not.
- Two machines running it at once publish a copy once.
- GitHub shows, per copy, whether the merged commit is deployed, waiting for an agent, or failed.

**Non-Goals:**

- Sites whose manifest says `data`. Their records live in the state folder outside git (`--state` is required for them), so there is no record to commit. `plan` exits 2 for such a site without `--data`, and the script reports that exit. A later slice can add them.
- Starting an agent for exit 4, or any vendor merge trigger.
- A workflow file. The script runs under any scheduler; a workflow for it can follow once a host can publish from CI with non-person credentials, as GitHub Pages can.

## Decisions

### A run works on the remote's head of the default branch

The script fetches the default branch and runs `git switch -C <default> <remote>/<default>`, then builds. Merges between runs collapse into the newest commit, and a revert is deployed like any other commit, because `plan` compares digests, not history. Alternative: one run per merge event. It would deploy commits that a newer merge already replaced, and would need ordering between runs.

### The build is a command from the environment

`RECONCILE_BUILD` is run with `sh -c` at the top of the checkout and must write `SITE/dist/<copy>/` for each copy. sitesync has no build step of its own (`mise run site:build` is this repository's), so the operator names it. The build runs code from the default branch, which is reviewed before it merges; the guide says so.

### One copy at a time, named by the operator

`RECONCILE_COPIES` lists the copies, space-separated, and the script runs `plan --copy COPY --detailed-exitcode --out SITE/.sitesync/plan-COPY.json` for each. Planning per copy keeps a claim, a deployment and an exit 4 to one copy each, and an adapter that is not set up on this machine is never asked. Reading the copies from the manifest would need a JSON parser in the script.

### A claim is a commit pushed without force; a fresh unreleased claim holds off others

At the start, after the fetch, the script fetches `refs/sitesync/claims/<site>/*`. Before `apply` it makes a commit with `git commit-tree` on the empty tree, whose parent is the fetched claim and whose message names the site, the copy, the commit, the state `claimed` and a random nonce read from `/dev/urandom`, and pushes it to `refs/sitesync/claims/<site>/<copy>` without force. Git refuses the push as a non-fast-forward when any other run pushed a claim after this run's fetch. The nonce keeps two machines from making the same commit object in the same second, which would let both pushes succeed.

A run that fetched a claim for the same commit, in state `claimed`, younger than `RECONCILE_CLAIM_SECONDS` (default 3600) stops that copy: another run is publishing it. When a copy ends in success or failure, the run pushes a child commit in state `released`. A run killed before its release blocks the same commit until the time limit passes; a newer commit is never blocked, since its claim names another commit. A copy that waits for an agent keeps its claim, so no other run publishes it while an agent carries out the work order.

Alternatives: a lock file on a shared disk (no shared disk between CI and a laptop), GitHub's own concurrency groups (only inside Actions), and a claim with no release (a stopped run would block its commit forever, or a second run would publish while the first is still publishing).

### Deployments are created per copy and commit, and reused

`RECONCILE_DEPLOYMENTS=github` (default) needs `RECONCILE_REPOSITORY` as `owner/name`. The script looks up a deployment for the commit in environment `<site>/<copy>` with `gh api repos/R/deployments?sha=…&environment=…` and creates one only when none exists, with `auto_merge: false` and empty `required_contexts`, so GitHub does not try to merge or wait for checks. Reuse keeps a rerun after a stopped run on the same deployment, and an agent copy from gaining a deployment per run. Statuses go to `…/deployments/ID/statuses`; `success` carries the record's `address` as `environment_url`. `RECONCILE_DEPLOYMENTS=none` skips GitHub entirely, for a repository on another host.

A deployment is created only once `plan` exits 3 or 4, so a rerun with nothing to do calls `gh` no time.

### The record is committed and pushed per copy before `success`

After `apply`, the script commits `SITE/records/<copy>.json` alone and pushes `HEAD` to the default branch without force. `success` follows the push, so GitHub never says a copy is deployed while git lacks its record. A refused push (a newer merge landed) posts `error`; the next run plans from the newer head and writes the record then.

### Exit statuses

0: every copy shows the head and its record is pushed. 4: at least one copy waits for an agent and none failed. 2: the lock, a dirty checkout, a refused claim, a claim in progress, or a refused push. Any other status of `plan` or `apply` ends the run with that status. On an error the run stops at that copy.

### The fake adapter gets a host mode for publish and status

When no rule answers and `SITESYNC_FAKE_HOST` names a folder, `publish` writes `<folder>/live-<copy>.json` with the request's digest and appends the digest to `<folder>/published.log`, and `status` answers from that file, or `live: null` when it is missing. This extends the existing host mode for rows and stays in a test program.

## Risks / Trade-offs

- [Two runs plan at once and one is slower] → The claim refuses the second push, and `apply`'s own status check skips a publish the host already shows.
- [A run is killed and its lock folder stays] → As with data-sync, the next run stops and names the lock; the guide says how to remove it after checking no run is going.
- [A commit's claim stays `claimed` after a kill] → It blocks only that commit, for at most `RECONCILE_CLAIM_SECONDS`.
- [Claims accumulate in `refs/sitesync/claims/`] → One ref per site and copy; its history grows by two small commits per deployment, all sharing the empty tree.
- [The build runs merged code with the run's credentials] → Run it only where the default branch is protected by review; keep the adapters file and state folder outside the checkout, as for data-sync.

## Migration Plan

Nothing to migrate. The script is new and optional; the Pages workflow stays as it is.
