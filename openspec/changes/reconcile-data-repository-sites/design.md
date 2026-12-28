# Design

## Context

See proposal.md for why. The facts that shape the approach:

- For any site run with `--state DIR`, the core reads and writes records in `DIR/records/` and builds in `DIR/dist/`. For a site with `data`, `plan` and `apply` refuse to run without `--state`, and refuse a data checkout that is off its default branch or has uncommitted changes.
- `plan` calls a record fresh when its digest, address and host id match what the host shows. It does not compare the record's `commit` or `data_commit` with the checkouts, so a later commit in either repository does not make a record stale.
- `plan` refuses a state folder whose `export/` differs from the data checkout's rows, so the export has to be written after the data checkout moves and before the build.
- `data-sync.sh` already commits pulled rows in the data checkout and pushes them to the data repository. The data repository is the private one; the code repository may be public.

## Goals / Non-Goals

**Goals:** the reconciler handles a site with `data` offline, with the record in git so a fresh runner sees it, and keeps every rule it has for a site without data.

**Non-Goals:** moving records out of the state folder in the core; changing `plan`, `apply`, `export` or row merging.

## Decisions

### The record lives in the data repository, at `<data root>/records/<copy>.json`

A record names a copy's address and host id, which for a private site should stay out of a public code repository. The data repository is private and already takes commits from `data-sync.sh`, so the record goes there, beside `data/`, the way `site/records/` sits beside `site/data/` for a site without data.

Alternatives: keep the record only in the state folder (rejected: a CI runner starts with an empty state folder, so every run would claim the copy and post a deployment for a record step, and two machines would disagree); commit it to the code repository (rejected: it names a private copy's address in a repository that may be public); teach the core to read records from the data root (rejected for this change: it changes `copy-publish` and the core's refusal of writes in the data checkout, while mirroring in the script needs no core change).

### The script mirrors the record between git and the state folder

Before `plan` for a copy, the run copies `<data root>/records/<copy>.json` to `<state>/records/<copy>.json`, or removes the state file when git has none, so git decides. The core still validates the record it reads, so a hostile record in the data repository gets the same refusals as one in the state folder. After `apply`, the run copies the state record into the data checkout, commits only that path, and pushes `HEAD` to the data repository's default branch without force. The data checkout is dirty only between `apply` and that commit, and the next copy's `plan` runs after the commit.

### The run writes the export itself

`plan` refuses a missing or stale export, and the export depends on the data checkout's commit, which the run has just moved. So the run runs `sitesync export` before `RECONCILE_BUILD`, and the build reads `$RECONCILE_STATE/export/` and writes `$RECONCILE_STATE/dist/<copy>/`. A record commit changes no rows file, so it changes neither the export nor the digest, and a rerun after it does nothing.

### A claim names the data commit; deployments name the code commit only

A claim gains a `data:` line, and the in-progress check compares both commits, so a claim for the same code commit and older rows does not hold off a run that publishes new rows. A commit id reveals nothing of the rows. Claims stay in the code repository, under the same ref, so one fetch reads every claim.

The GitHub deployment stays keyed by the code commit: GitHub's lookup filters by `sha` and environment only, and a data-only publish adds statuses to that commit's deployment. The run does not write the data commit into GitHub.

### New settings

`RECONCILE_DATA` (the data root, absolute; unset means a site without data), `RECONCILE_DATA_DEFAULT_BRANCH` (default `main`) and `RECONCILE_DATA_REMOTE` (default `origin`). The run refuses `RECONCILE_DATA` for a site whose manifest has no `data`, through the core's own refusal of `--data`.

## Risks / Trade-offs

- [A data-only publish reuses the code commit's deployment, so GitHub shows a second `success` on one deployment] → the guide says so; the deployment's history still lists each publish.
- [The record in git and the state record can differ when a person runs `apply` by hand] → the next run copies git's record over the state one; `plan` then plans a record step, and the run pushes the record the host matches.
- [A record pushed to the data repository triggers its own CI] → the commit changes only `records/`, which `data-sync.sh` and `check` ignore.

## Migration Plan

A site already deployed by hand with its record only in its state folder: the first run finds no record in git, plans a record step, writes it, and pushes it. Nothing is published again when the host shows the build.
