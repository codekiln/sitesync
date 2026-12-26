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
