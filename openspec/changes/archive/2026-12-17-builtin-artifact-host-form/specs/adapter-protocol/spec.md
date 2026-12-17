# Spec Delta

## ADDED Requirements

### Requirement: An adapter may ask for the build in status

The core SHALL accept `status_build` in a `describe` answer only as `true` or `false`, and SHALL read a missing key as `false`. To an adapter that says `status_build: true`, every `status` request in `plan` and `apply` SHALL carry `dir`, an absolute path to a folder holding the build the answer is compared with, and `digest`, that build's digest. Other adapters SHALL get `status` requests without either key.

#### Scenario: An adapter that asks for the build

- **WHEN** an adapter's `describe` says `status_build: true` and `plan` asks it for `status`
- **THEN** the request holds `dir`, the absolute path of the copy's build folder, and `digest`, the build digest `plan` compares the answer with

#### Scenario: An adapter that does not ask

- **WHEN** an adapter's `describe` answer has no `status_build` key
- **THEN** its `status` requests hold neither `dir` nor `digest`

#### Scenario: A describe answer with a malformed status_build

- **WHEN** an adapter answers `describe` with `"status_build":"yes"`
- **THEN** the core refuses the answer, publishes nothing, and exits 2
