# Spec Delta

## ADDED Requirements

### Requirement: A static host serves no ability

The adapter SHALL answer `describe` with an empty `abilities` list, and SHALL refuse a `status` or `publish` request whose `abilities` names any ability; `{}` is accepted.

#### Scenario: Describe

- **WHEN** the adapter receives `{"v":1,"op":"describe"}`
- **THEN** its answer holds `"abilities": []`

#### Scenario: A publish that asks for a model

- **WHEN** a publish request holds `"abilities": {"ai": {}}`
- **THEN** the adapter answers `ok:false` and pushes nothing
