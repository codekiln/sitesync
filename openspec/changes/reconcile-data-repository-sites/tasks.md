# Tasks

## 1. The script

- [ ] 1.1 Add `RECONCILE_DATA`, `RECONCILE_DATA_DEFAULT_BRANCH` and `RECONCILE_DATA_REMOTE` to `docs/examples/reconcile.sh` and its header; the header check in `reconcile_example.rs` passes.
- [ ] 1.2 For a site with data, fetch and move the data checkout, refuse its changes, run `sitesync export`, and pass `--data`, `--data-default-branch` and `--state` to `plan` and `apply`; verified by the first-publish test.
- [ ] 1.3 Mirror the record between `<data root>/records/` and `<state>/records/`, commit only the record in the data checkout, and push it without force; verified by the record-commit, rerun and fresh-state tests.
- [ ] 1.4 Add the data commit to claims and to the in-progress check; verified by the two-runs test.

## 2. The acceptance test

- [ ] 2.1 Give `reconcile_example.rs` a bare data repository and a data root, and cover a first publish, a rerun, a code merge, a data-only change, two runs started together, exit 4, and a refused push to the data repository; `cargo test -p sitesync --test reconcile_example` passes.

## 3. Documentation

- [ ] 3.1 Update `docs/reconcile.md` (settings, the record in the data repository, the claim, the tests) and `docs/data-repository.md` (where the reconciler keeps a record); `mise run ci` passes.

## Workflow follow-up

- Archive the change after the pull request merges.
