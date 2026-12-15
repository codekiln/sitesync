# Spec Delta

## MODIFIED Requirements

### Requirement: Apply

`sitesync apply` SHALL refuse a plan whose commit is not HEAD, a checkout with changes outside `records/` and `.sitesync/`, a branch that is not the default branch, and a build whose digest differs from the plan's. It SHALL skip a step whose copy already shows the planned digest, or leave that skip to the adapter's `publish` when the adapter says `checks_from: true`, and SHALL write a copy's record only after the copy's status shows the planned digest.

#### Scenario: Apply twice

- **WHEN** a plan is applied, then applied again
- **THEN** the second run publishes nothing and changes no record

#### Scenario: Stale plan

- **WHEN** a commit lands after `plan` ran
- **THEN** `apply` refuses the plan and exits 2

#### Scenario: Build changed after the plan

- **WHEN** a file in `dist/claude/` changes after `plan`
- **THEN** `apply` refuses that step and exits 2

#### Scenario: Crash after a publish, before the record

- **WHEN** `apply` stops after the host accepted a publish and before the record was written, and `plan` and `apply` run again
- **THEN** the new plan holds a `record` step for that copy, and `apply` writes the record and publishes nothing

## ADDED Requirements

### Requirement: One read of the copy before a publish

For a `publish` step whose adapter's `describe` says `checks_from: true`, `apply` SHALL send `publish` without asking for `status` first, and SHALL leave the check against the plan's `from` to the adapter. `apply` SHALL ask for `status` before a `record` step, before a publish through any other adapter, when `resume` restarts a step because a write call has no saved result, and when a resumed step's pending request is a `status` request.

#### Scenario: A publish through an agent-step adapter reads the copy once

- **WHEN** `apply` carries out a `publish` step through the ChatGPT Sites adapter
- **THEN** the agent reads the Site's state once before the first write call, and once more after the publish

#### Scenario: A copy changed after the plan is still refused

- **WHEN** someone changes the copy between `plan` and `apply` to a digest that is neither the plan's `from` nor its `to`, and its adapter says `checks_from: true`
- **THEN** the adapter answers `ok:false`, no write call is made for that copy, no record is written for it, and `apply` exits 2

#### Scenario: An adapter that does not check from

- **WHEN** a copy's adapter does not say `checks_from: true`
- **THEN** `apply` asks for `status` before it sends `publish`, as before

#### Scenario: A restarted step whose write has no result

- **WHEN** `resume` restarts a publish step because a write call has no saved result
- **THEN** `apply` asks for `status` first, and writes the record without publishing when the copy shows the planned digest

#### Scenario: A restart whose status needs the agent

- **WHEN** the restarted step's `status` request stops for the agent, and `resume` runs again with its saved results
- **THEN** `apply` sends that `status` request again with the results, and sends no `publish` in its place

#### Scenario: The adapter changes while a publish waits for the agent

- **WHEN** `apply` skipped its `status` read for a step, the step's `publish` stopped for the agent, and before `resume` the copy's adapter no longer says `checks_from: true`
- **THEN** `resume` refuses the order, sends no `publish`, and exits 2
