# Proposal

## Why

A private copy runs the reconciler with `RECONCILE_DEPLOYMENTS=none`, and then only the exit status tells a deployed copy from one that waits for an agent. With GitHub reporting on, the success status of a site with data sends the copy's address, read from a record that lives in the private data repository, to a code repository anyone may read. No test ran the documented script as a private copy runs it: split data, a private collection, a stamped build and an agent copy together.

## What Changes

- The reconciler ends each run that reaches the copies with one line on standard output that lists the copies deployed, queued for an agent and already current.
- A new setting, `RECONCILE_ADDRESSES`, chooses whether a `success` status carries the copy's address (`record`) or none (`none`). It defaults to `record`, and to `none` for a site with data, which refuses `record`.
- Offline tests run `docs/examples/reconcile.sh` with `RECONCILE_DEPLOYMENTS=none` against the fake host, a code repository and a separate data repository that holds a published and a private collection. Two tests break the build or the script on purpose and check that the same checks report the problem.
- `docs/reconcile.md` describes the summary line, the setting and the tests.

Exit 4 stays the attended path: nothing here publishes a Claude artifact or a ChatGPT Site without an agent session.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `deploy-reconcile`: a run reports each copy's outcome on its last line, and a status sends no address when the record is private.

## Impact

- `docs/examples/reconcile.sh` and `docs/reconcile.md`.
- `crates/sitesync/tests/reconcile_example.rs`, which `mise run ci` runs through `cargo test`.
- No change to the SDK, the CLI, row merging or any adapter.
