# Spec Delta

## ADDED Requirements

### Requirement: The adapter reports the schema stored with each row

The adapter SHALL answer `describe` with `row_schema: true`, and SHALL send each pulled row's `schema` as the positive integer the reader's document holds for that row, and none when the document holds none or holds anything else.

#### Scenario: A row stored by a page at schema 2

- **WHEN** a row in a reader's document holds `"schema": 2`
- **THEN** the pull row carries `"schema": 2`

#### Scenario: A row stored before schemas were numbered

- **WHEN** a row in a reader's document holds no `schema`
- **THEN** the pull row carries none
