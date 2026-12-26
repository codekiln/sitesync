# Spec Delta

## ADDED Requirements

### Requirement: The adapter reports the schema stored with each row

The adapter SHALL answer `describe` with `row_schema: true`, and SHALL send each pulled row's `schema` as the positive integer the reader's document holds for that row under `_schema`, and none when the document holds none or holds anything else. A key `schema` in the document stays a field. A `restore` request that carries `schema` SHALL write it as `_schema` in every restored row.

#### Scenario: A row stored by a page at schema 2

- **WHEN** a row in a reader's document holds `"_schema": 2`
- **THEN** the pull row carries `"schema": 2`

#### Scenario: A row stored before schemas were numbered

- **WHEN** a row in a reader's document holds no `_schema`
- **THEN** the pull row carries none

#### Scenario: A field named schema

- **WHEN** a row in a reader's document holds `"schema": "contact-v2"` and `"_schema": 3`
- **THEN** the pull row carries `"schema": 3` and the field `schema` with `contact-v2`

#### Scenario: A restore at schema 2

- **WHEN** a `restore` request carries `"schema": 2`
- **THEN** every row the adapter writes into a reader's document holds `"_schema": 2`
