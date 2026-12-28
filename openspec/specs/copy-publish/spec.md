# copy-publish Specification

## Purpose

Each copy of a site has a record in git and a build folder with a digest, so the core can say exactly which copies are out of date, publish only those, and show that a second run has nothing to do.

## Requirements

### Requirement: Copy records

A copy's record SHALL hold only the keys `v`, `site`, `copy`, `address`, `host_id`, `digest` and `commit`, and, for a site with `data`, `data_commit`, the commit of the data checkout the copy was published from. `check` SHALL fail a record with any other key, and a record with `data_commit` in a site without `data`.

#### Scenario: A record with an extra key

- **WHEN** `records/claude.json` holds a `token` key
- **THEN** `sitesync check` reports it and exits 1

#### Scenario: A record of a site with data

- **WHEN** `apply` publishes a copy of a site with `data`
- **THEN** the copy's record holds `commit` and `data_commit`, and no name or address of the data repository

### Requirement: Build digest

The digest of a build folder SHALL depend only on the paths and bytes of its regular files, and the core SHALL refuse a build folder that holds a symbolic link or any other non-regular file.

#### Scenario: Same files, same digest

- **WHEN** the same build folder is digested twice, or copied elsewhere and digested
- **THEN** both digests are equal

#### Scenario: A link in the build

- **WHEN** `dist/pages/notes.txt` is a symbolic link to a file outside the build
- **THEN** `plan` refuses the build and names the link

### Requirement: Plan

`sitesync plan` SHALL list a publish step for each copy whose live digest differs from its build's digest, SHALL write nothing to any host, and with `--detailed-exitcode` SHALL exit 0 when there is no step and 3 when there is at least one.

#### Scenario: Nothing to do

- **WHEN** every copy's adapter reports the digest of its build
- **THEN** `plan` prints nothing and exits 0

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

### Requirement: Plan selected copies

`sitesync plan --copy COPY`, given once per copy, SHALL ask only those copies' adapters and digest only those copies' builds, and SHALL refuse a name that is not one of the site's copies.

#### Scenario: Only the Pages copy

- **WHEN** a site lists `claude`, `chatgpt` and `pages`, the adapters file has only `pages`, and `plan --copy pages` runs
- **THEN** `plan` asks only the `pages` adapter and writes a plan whose steps name only `pages`

#### Scenario: A name that is not a copy

- **WHEN** `plan --copy web` runs on a site without a `web` copy
- **THEN** `plan` exits 2 and starts no adapter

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

### Requirement: Apply checks the data checkout

For a site with `data`, `sitesync apply` SHALL refuse a plan when the data checkout's HEAD is not the plan's `data_commit`, when the data checkout has uncommitted changes or is off its default branch, and when the export differs from the one that commit gives. It SHALL publish nothing and write no record in each case.

#### Scenario: Rows merged after the plan

- **WHEN** a commit lands in the data checkout after `plan` ran
- **THEN** `apply` refuses the plan, publishes nothing, and exits 2

#### Scenario: Uncommitted rows at apply

- **WHEN** a rows file in the data checkout has uncommitted changes when `apply` runs
- **THEN** `apply` refuses the plan and exits 2

#### Scenario: An export changed after the plan

- **WHEN** a file under `<state>/export/` changes after `plan` ran
- **THEN** `apply` refuses the plan and exits 2
