# Spec Delta

## ADDED Requirements

### Requirement: The adapter reports the schema an issue form applied

The adapter SHALL answer `describe` with `row_schema: true`, and SHALL send a pulled row's `schema` as N when the issue carries exactly one label of the form `schema:<N>` with N a positive integer, and none otherwise.

#### Scenario: An issue from a form at schema 2

- **WHEN** an issue carries the labels `sitesync row`, `site:recipes`, `collection:comments` and `schema:2`
- **THEN** the pull row carries `"schema": 2`

#### Scenario: An issue with two schema labels

- **WHEN** an issue carries `schema:1` and `schema:2`
- **THEN** the pull row carries no `schema`
