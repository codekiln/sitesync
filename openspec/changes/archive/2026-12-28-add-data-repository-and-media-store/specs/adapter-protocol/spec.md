# Spec Delta

## ADDED Requirements

### Requirement: A pulled row may say which schema wrote it

The `describe` answer SHALL accept an optional boolean `row_schema`, false when absent. A pull row SHALL accept an optional `schema`, a positive integer, only from an adapter that says `row_schema: true`; the core SHALL refuse the answer of any other adapter that sends it, and a `schema` that is not a positive integer.

#### Scenario: A row with its schema

- **WHEN** an adapter that says `row_schema: true` answers `{"row":{"id":"r1-m1","schema":2,"fields":{…}}}`
- **THEN** the core reads the row as written under schema 2

#### Scenario: A schema that is not a number

- **WHEN** a pull row holds `"schema": "2"`
- **THEN** the core refuses the answer and exits 2

#### Scenario: An adapter that did not describe row schemas

- **WHEN** an adapter without `row_schema: true` sends a row with `schema`
- **THEN** the core refuses the answer and exits 2

### Requirement: A restore carries the schema to an adapter that reports it

A `restore` request SHALL carry `schema`, the manifest's schema number, when the adapter's `describe` says `row_schema: true`, and SHALL carry no `schema` otherwise.

#### Scenario: A restore at schema 2

- **WHEN** the manifest is at schema 2 and `apply` sends a restore to an adapter that says `row_schema: true`
- **THEN** the request holds `"schema": 2`
