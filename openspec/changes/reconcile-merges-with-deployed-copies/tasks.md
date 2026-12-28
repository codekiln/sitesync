# Tasks

## 1. A fake host that remembers publishes

- [x] 1.1 Give `sitesync-fake-adapter` a host mode for `publish` and `status` under `SITESYNC_FAKE_HOST`, documented in its header comment; verify `cargo test -p sitesync` still passes

## 2. The reconciler script

- [x] 2.1 Write `docs/examples/reconcile.sh`: settings from the environment, lock, clean-checkout check, fetch and switch to the remote's default branch head, build, and `plan --copy COPY --detailed-exitcode` per copy; verify with the rerun case in 3.1
- [x] 2.2 Add the claim: fetch claims at the start, refuse a fresh unreleased claim for the same commit, push a new claim without force before `apply`, release it after success or failure; verify with the two-machine cases in 3.1
- [x] 2.3 Add `apply`, the record commit `🍱 chore(site): record the COPY copy of SITE` and a push without force; verify with the first-merge case in 3.1
- [x] 2.4 Add GitHub deployments through `gh`: find or create, `queued`, `in_progress`, `success` with the record's address, `error` on failure; verify the `gh` stand-in's log in 3.1
- [x] 2.5 Handle exit 4: deployment `queued` with "needs an agent session", print the work order, push nothing; verify with the agent case in 3.1

## 3. Acceptance test

- [x] 3.1 Write `crates/sitesync/tests/reconcile_example.rs` with a bare repository, the fake host and a `gh` stand-in, covering: merge A publishes with one `success` deployment; a rerun publishes and writes nothing; B and C with no run between deploy C only; two runs together publish once (both the refused claim push and the claim in progress); a run stopped after the publish writes only the record next time; an agent copy stays `queued` and pushes nothing; a revert of C redeploys B's digest; plus a held lock and a dirty checkout. Verify `cargo test -p sitesync --test reconcile_example` passes
- [x] 3.2 Add static checks on the script to the test: no push with force, settings named in the header; verify a forced push fails the check

## 4. Documentation

- [x] 4.1 Write `docs/reconcile.md` per `.rulesync/rules/communication-style.md`, and link it from `docs/data-sync.md` and `docs/architecture.md`; verify `mise run ci` passes its doc checks
- [x] 4.2 Run `mise run ci` and verify it passes

## Workflow follow-up

- Archive the change after slice 1 merges and the deploy-reconcile spec is synced.
