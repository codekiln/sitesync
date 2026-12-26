# Spec Delta

## MODIFIED Requirements

### Requirement: Copy records

A copy's record SHALL hold only the keys `v`, `site`, `copy`, `address`, `host_id`, `digest` and `commit`, and, for a site with `data`, `data_commit`, the commit of the data checkout the copy was published from. `check` SHALL fail a record with any other key, and a record with `data_commit` in a site without `data`.

#### Scenario: A record with an extra key

- **WHEN** `records/claude.json` holds a `token` key
- **THEN** `sitesync check` reports it and exits 1

#### Scenario: A record of a site with data

- **WHEN** `apply` publishes a copy of a site with `data`
- **THEN** the copy's record holds `commit` and `data_commit`, and no name or address of the data repository

## ADDED Requirements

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
