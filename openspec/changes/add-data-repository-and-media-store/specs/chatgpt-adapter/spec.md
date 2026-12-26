# Spec Delta

## ADDED Requirements

### Requirement: The adapter reports the schema stored with each row

The adapter SHALL answer `describe` with `row_schema: true`, and SHALL send each pulled row's `schema` as the positive integer in the rows table's `schema` column, and none when the table has no such column or the value is null or anything else.

#### Scenario: A table with a schema column

- **WHEN** a table row's `schema` column holds 2
- **THEN** the pull row carries `"schema": 2`

#### Scenario: A table without the column

- **WHEN** the rows table has no `schema` column
- **THEN** every pull row carries no `schema`
