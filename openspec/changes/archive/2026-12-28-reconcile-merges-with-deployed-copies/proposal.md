# Proposal

## Why

After a reviewed pull request merges, nothing in sitesync makes each hosted copy run that commit. `plan` and `apply` can publish exactly the build that differs and record what each host shows, but a person has to start them after every merge, so "merged" is easy to mistake for "deployed". This change is the first slice of issue #203: a script that a schedule or a merge event runs, which brings every copy in line with the default branch's head and says so on GitHub.

## What Changes

- A reconciler script, `docs/examples/reconcile.sh`, built the way `docs/examples/data-sync.sh` is: a lock in the state folder, a refusal of a checkout with uncommitted changes, and every setting from the environment. Each run works on the default branch's head only, so merges that land between runs are deployed once, as the newest commit.
- For each copy it builds the site, runs `sitesync plan --copy COPY --detailed-exitcode`, and on exit 3 runs `sitesync apply`, then commits the record with the message `🍱 chore(site): record the COPY copy of SITE` and pushes it to the default branch without force.
- Before it applies, a run claims the copy by pushing a new commit to `refs/sitesync/claims/<site>/<copy>`, so a second machine's run is refused as a non-fast-forward and publishes nothing.
- The script reports each copy's progress as a GitHub deployment in the environment `<site>/<copy>`, through `gh`: `queued`, then `in_progress`, then `success` with the record's address, written only after the record is pushed. The core stays as it is: it opens no network connection and reads no clock.
- A copy whose adapter needs an AI agent (exit 4) keeps its deployment `queued` with the description "needs an agent session", has its work order printed, and gets nothing pushed. The attended path for that work order stays as it is.
- A synthetic acceptance test, `crates/sitesync/tests/reconcile_example.rs`, runs the script against the scripted fake adapter, a bare repository and a stand-in for `gh`. The fake adapter gains a host mode for `status` and `publish`, so a test can publish builds and read back what the host shows.
- A guide, `docs/reconcile.md`, linked from `docs/data-sync.md` and `docs/architecture.md`.

Out of scope: the release metadata slice of #203 (`sitesync-build.json`, a changelog, a "new version" banner), live trials of vendor merge triggers, any real host or account, changes to the Pages workflow, and unattended agent runs (#199).

## Capabilities

### New Capabilities

- `deploy-reconcile`: an unattended run that brings every copy of a site in line with the default branch's head, claims each copy so only one machine publishes it, and reports each copy's state as a GitHub deployment.

### Modified Capabilities

None. `plan`, `apply` and records keep their requirements in `copy-publish`.

## Impact

- New files: `docs/examples/reconcile.sh`, `docs/reconcile.md`, `crates/sitesync/tests/reconcile_example.rs`.
- Changed: `crates/sitesync/src/bin/sitesync-fake-adapter.rs` (a test program; host mode for `status` and `publish`), `docs/data-sync.md` and `docs/architecture.md` (links).
- No change to the SDK or the CLI, and no new crate.
