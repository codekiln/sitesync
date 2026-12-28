## ADDED Requirements

### Requirement: A key the page keeps for itself never becomes a field

`pull` SHALL ignore every key of a row in a reader's document that starts with `_`, of any type, such as `_schema` or a version key the page writes. Such a key SHALL never become a field and SHALL never make the adapter skip the row. `_schema` keeps its meaning as the row's schema number.

#### Scenario: A row with a version key

- **WHEN** a row in a reader's document holds `"_schema": 1`, `"_version": 3` and `"text": "A made-up note."`
- **THEN** the pull row carries `"schema": 1` and the single field `text`

#### Scenario: A page key that holds a list or object

- **WHEN** a row in a reader's document holds `"_version": {"base": 2}` and `"_seen": [1, 2]` beside its fields
- **THEN** the row is pulled with its fields and neither key, and nothing is skipped
