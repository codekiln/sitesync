# Proposal

## Why

`docs/examples/reconcile.sh` stops at a site whose manifest names `data`: it runs `plan` without `--data` and `--state`, so `plan` exits 2, and the copy's record would land in the state folder, where no other machine and no later run on a fresh runner can see it. A site that keeps its rows in a private data repository therefore has no unattended deploy, which is the second slice of issue #203.

## What Changes

- `reconcile.sh` gains a setting, `RECONCILE_DATA`, the data root in a checkout of the data repository, with `RECONCILE_DATA_DEFAULT_BRANCH` and `RECONCILE_DATA_REMOTE`. When it is set, each run also fetches the data repository's default branch, moves the data checkout to its head, refuses a data checkout with uncommitted changes, runs `sitesync export` before the build, and gives `plan` and `apply` `--data` and `--state`.
- The record of each copy of such a site is kept in git in the data repository, at `<data root>/records/<copy>.json`. Before `plan`, the run puts that file into the state folder, where the core reads records, and removes a state record that git lacks. After `apply`, it copies the state record back, commits only that file in the data checkout with the message `🍱 chore(site): record the COPY copy of SITE`, and pushes it to the data repository's default branch without force.
- A refused push to the data repository ends the run with status 2, posts `error`, and releases the claim, as a refused push to the code repository does.
- A claim of such a site also names the data commit, so a run for new rows at the same code commit is not held off by a released or older claim, and a claim in progress for the same pair of commits holds off a second run.
- A change that lands only in the data repository is published like a code merge: the export changes, so the build's digest changes, and `plan` exits 3.
- The synthetic acceptance test gains a bare data repository: a first publish, a rerun that does nothing, a code merge that publishes, a data-only change, two runs started together, a copy that needs an agent, and a refused push to the data repository.
- `docs/reconcile.md` describes the settings and drops the limit that says such a site is not handled.

Out of scope: the core's record location, which stays the state folder; row merging; any live host or account.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `deploy-reconcile`: a run handles a site whose rows live in a data repository, keeps its records in that repository, and names the data commit in its claims.

## Impact

- Changed: `docs/examples/reconcile.sh`, `crates/sitesync/tests/reconcile_example.rs`, `docs/reconcile.md`, and a sentence in `docs/data-repository.md` on where the reconciler keeps a record.
- No change to the SDK, the CLI, row merging or any adapter, and no new crate.
