# Spec Delta

## ADDED Requirements

### Requirement: State outside the working tree

`plan`, `apply`, `pull`, `check` and `resume` SHALL accept `--state DIR`, and SHALL then read and write each copy's record as `DIR/records/<copy>.json`, ignore `SITE/records/`, read each copy's build from `DIR/dist/<copy>/` instead of `SITE/dist/<copy>/`, and keep the plan, work orders, saved results and publish stage under `DIR` instead of `SITE/.sitesync/`.

#### Scenario: Apply with state outside

- **WHEN** `sitesync apply site/chat PLAN --state /home/sam/.local/state/sitesync/sites/sam-sitesync/chat` publishes the `claude` copy
- **THEN** the record is written to that folder's `records/claude.json`, nothing is written under `site/chat/`, and `git status` shows no change

### Requirement: The state folder is checked

The core SHALL refuse a state folder inside the site's working tree, behind a symbolic link, or writable by a user other than its owner, and SHALL apply to a record read from it every check it applies to one read from `SITE/records/`.

#### Scenario: A state folder inside the checkout

- **WHEN** `--state` names `site/chat/state-mine`
- **THEN** the command refuses it, starts no adapter, and exits 2

#### Scenario: Plan ignores the committed records

- **WHEN** `site/chat/records/pages.json` names one address and `DIR/records/` holds no `pages.json`
- **THEN** `plan` sends the `pages` adapter `record: null`

#### Scenario: Resume keeps the state folder

- **WHEN** an apply run with `--state DIR` stops for the agent, and `sitesync resume ORDER` is run without `--state`
- **THEN** resume uses the `DIR` the order recorded, and writes the record to `DIR/records/`, not `SITE/records/`
