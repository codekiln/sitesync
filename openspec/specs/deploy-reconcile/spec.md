# deploy-reconcile Specification

## Purpose

Let a schedule or a merge event bring every copy of a site in line with the default branch's head with no person present, publish each build once across machines, and show each copy's state as a GitHub deployment.

## Requirements

### Requirement: A run deploys the default branch's head

The reconciler SHALL fetch the default branch, move its checkout to the branch's head as the remote holds it, build the site there, and plan and apply only that commit. Merges that landed since the last run SHALL be deployed as the newest commit alone.

#### Scenario: First merge

- **WHEN** merge A lands and the reconciler runs
- **THEN** the copy shows A's build, the default branch holds a record commit for the copy, and one deployment for A ends `success`

#### Scenario: Two merges between runs

- **WHEN** merges B and C land and the reconciler then runs once
- **THEN** it publishes C's build only and creates no deployment for B

#### Scenario: A revert

- **WHEN** C is deployed, a revert of C lands, and the reconciler runs
- **THEN** the copy shows the same digest it showed for B

### Requirement: A run with nothing to deploy changes nothing

When `plan --detailed-exitcode` exits 0 for every copy, the reconciler SHALL publish nothing, push nothing, create no deployment and post no deployment status.

#### Scenario: A rerun

- **WHEN** the reconciler runs twice with no merge between the runs
- **THEN** the second run publishes nothing, pushes nothing and calls `gh` no time

### Requirement: One run at a time on one machine, from a clean checkout

The reconciler SHALL take a lock in its state folder and SHALL stop, changing nothing, when another run holds it. It SHALL stop, changing nothing, when its checkout has uncommitted changes.

#### Scenario: A held lock

- **WHEN** the lock folder exists when a run starts
- **THEN** the run exits 2, publishes nothing, and leaves the lock in place

#### Scenario: Uncommitted changes

- **WHEN** a tracked file in the checkout has a change
- **THEN** the run exits 2 and publishes nothing

### Requirement: A run claims a copy before it applies

Before `apply`, the reconciler SHALL push, without force, a new commit naming the site, the copy and the deployed commit to `refs/sitesync/claims/<site>/<copy>`, whose parent is the claim the run fetched when it started. When the push is refused, the run SHALL publish nothing to that copy and exit 2.

#### Scenario: Two machines start together

- **WHEN** two runs on two machines fetch the same claim and both plan a publish
- **THEN** one run's claim push succeeds and it publishes; the other's push is refused as a non-fast-forward and it publishes nothing

### Requirement: A claim in progress holds off a later run

A run SHALL stop a copy, publishing nothing and exiting 2, when the claim it fetched names the same commit, was not released, and is younger than the claim's time limit. A run SHALL push a release on top of its own claim when the copy succeeds or fails, and SHALL keep the claim when the copy waits for an agent.

#### Scenario: A second run starts while the first publishes

- **WHEN** a run fetches a claim for the same commit that another run pushed a minute earlier and has not released
- **THEN** it publishes nothing to that copy and exits 2

#### Scenario: A run stopped after the publish

- **WHEN** a run publishes, fails before it writes the record, and the reconciler runs again
- **THEN** the next run writes and pushes only the record and publishes nothing

### Requirement: A record is committed and pushed after apply

After `apply` writes a copy's record, the reconciler SHALL commit only that record with the message `🍱 chore(site): record the <copy> copy of <site>` and push it to the default branch without force.

#### Scenario: The record commit

- **WHEN** a run publishes the `pages` copy of `reading-list`
- **THEN** the default branch's newest commit changes only `records/pages.json` and its message is `🍱 chore(site): record the pages copy of reading-list`

### Requirement: Each copy's progress is a GitHub deployment

For a copy it publishes, the reconciler SHALL use one deployment in the environment `<site>/<copy>` for the deployed commit, creating it when none exists, and post `queued`, then `in_progress` before `apply`, then `success` with the record's address only after the record is pushed. A failed apply or push SHALL post `error`. Only the script SHALL call GitHub; the core SHALL not.

#### Scenario: Statuses in order

- **WHEN** a run publishes the `pages` copy for commit A
- **THEN** the deployment for A in `reading-list/pages` gets `queued`, `in_progress` and `success`, in that order, and `success` names the record's address

### Requirement: A copy that needs an agent waits for one

When `plan` or `apply` exits 4 for a copy, the reconciler SHALL leave the copy's deployment `queued` with the description "needs an agent session", print the work order, push nothing for that copy, and exit 4 once every other copy is done. It SHALL start no agent.

#### Scenario: A Claude copy

- **WHEN** the `claude` copy's adapter answers `status` with tool calls
- **THEN** the run prints the work order, the deployment for the commit in `reading-list/claude` is `queued` with "needs an agent session", no claim and no record are pushed, and the run exits 4
