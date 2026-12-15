# Spec Delta

## ADDED Requirements

### Requirement: Describe lists the abilities a host can serve

A `describe` answer MAY hold `abilities`, a list of distinct ability names from the manifest's vocabulary, naming each ability the adapter's host can serve for a copy whose entry is `use`. The core SHALL treat a missing `abilities` as an empty list, and SHALL refuse an answer whose list holds an unknown or repeated name.

#### Scenario: An old adapter

- **WHEN** an adapter answers `describe` without `abilities`
- **THEN** the core accepts the answer and treats the adapter as serving no ability

#### Scenario: An unknown ability in an answer

- **WHEN** a `describe` answer holds `"abilities": ["ai", "mind-reading"]`
- **THEN** the core refuses the answer, names `mind-reading`, and exits 2

### Requirement: A use the adapter cannot serve stops check, plan and apply

`check --adapters`, `plan` and `apply` SHALL report a problem for every feature whose entry on a copy is `use` when that copy's adapter does not list the feature's ability in `describe`, and `plan` and `apply` SHALL publish no copy that has such a problem.

#### Scenario: A model on GitHub Pages

- **WHEN** the coach feature's `pages` entry is `use` and the Pages adapter lists no abilities
- **THEN** `check --adapters` prints a problem naming `coach`, `ai` and `pages` and exits 1, and `plan --copy pages` writes no plan

#### Scenario: Every use is served

- **WHEN** every `use` entry names an ability its copy's adapter lists
- **THEN** `check --adapters` reports no feature problem

### Requirement: Status and publish carry the abilities the copy uses

For an adapter whose `describe` holds `abilities`, every `status` and `publish` request SHALL hold `abilities`, an object from each ability some feature uses on this copy to its options, which is `{}` when the copy uses none. The value for `connectors` SHALL be `{"servers": [{"server": S, "tools": [T, …]}, …]}`, each server once with the union of its tools, both sorted; every other value SHALL be `{}`. An adapter without `abilities` in `describe` SHALL receive no `abilities` key.

#### Scenario: A copy that uses two features

- **WHEN** the claude copy uses an `ai` feature and a `speech` feature
- **THEN** its publish request holds `"abilities": {"ai": {}, "speech": {}}`

#### Scenario: A copy that uses nothing

- **WHEN** every feature's entry on the claude copy is `link` or `none`
- **THEN** its status and publish requests hold `"abilities": {}`

#### Scenario: An adapter that predates abilities

- **WHEN** an adapter's `describe` has no `abilities` and the site has no feature that uses its copy
- **THEN** its requests are unchanged from before this change

### Requirement: Plan shows the abilities each publish grants

`plan` SHALL print, for each copy it will publish, the abilities the copy will use, and for `connectors` each server and tool, so the person who runs `apply` sees every grant before it is made.

#### Scenario: A new connector tool

- **WHEN** a pull request adds `create_event` to a connectors feature used on `claude`
- **THEN** `plan` prints the claude copy's publish with `connectors: Calendar (create_event, list_events)`

### Requirement: A build that uses features ships its manifest

When a copy uses at least one feature, `plan` SHALL refuse a build `dist/<copy>/` that does not hold a `sitesync.json` byte for byte equal to the site's manifest, so a change to `features` always changes the build's digest.

#### Scenario: A build without the manifest

- **WHEN** the coach's `dist/claude/` lacks `sitesync.json`
- **THEN** `plan` exits 2 and names the file
