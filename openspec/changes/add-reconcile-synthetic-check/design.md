# Design

## Context

`docs/examples/reconcile.sh` already reports each copy to GitHub as a deployment and exits 4 when a copy waits for an agent. With `RECONCILE_DEPLOYMENTS=none` a caller saw only the exit status and free-text messages. The existing tests in `crates/sitesync/tests/reconcile_example.rs` run the script against a bare code repository, a bare data repository, the fake adapter in host mode and a `gh` stand-in.

## Goals / Non-Goals

**Goals:**

- Let a private copy tell a deployed copy from a queued one without GitHub.
- Keep an address read from a private record off GitHub.
- Run the documented script end to end as a private copy would, offline, and show that a broken build or a misreporting script fails the check.

**Non-Goals:**

- Publishing a Claude artifact or a ChatGPT Site without an agent session.
- Any change to the SDK, the CLI, row merging, uploads or database views.

## Decisions

- **One summary line, last on standard output.** A wrapper or a person reads one line. A JSON report would need a parser in shell and adds little for three lists. The line is printed on exit 0 and 4; a run that stops with an error prints none, so a missing line means the run did not finish.
- **`RECONCILE_ADDRESSES` with a default chosen by data.** Dropping the address for every site would remove a useful link for public sites. A site with data refuses `record` because its records are kept in the data repository precisely because they are private; allowing an override would make the leak one setting away.
- **The fake adapter's host mode is the publish host.** `sitesync-fake-sync-host` serves the offline-sync row contract and has no publish or status operation, so the synthetic tests use the fake adapter in host mode, as the other reconciler tests do. Neither opens a connection beyond the machine.
- **Breakage is shown by running the same checker on a broken setup.** One test uses a build that also reads the private file from the data clone; another runs a copy of the script whose agent branch reports the copy as deployed. The checker is the same function the passing tests use, so a change that weakens it fails those tests.

## Risks / Trade-offs

- [A wrapper that parsed the previous free-text messages] → The messages are unchanged; the summary line is added after them.
- [A private copy that wanted the address link] → It can keep its records beside the code and set `RECONCILE_ADDRESSES=record`; a site with data cannot.
