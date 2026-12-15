## ADDED Requirements

### Requirement: A row's author name is the reader's own text

`pull` SHALL answer a row's top-level `author_name` as the row's author name when it is text that meets the author-name rule of the `row-merge` capability, and SHALL treat it as text the reader wrote, never as an identity. Any other `author_name` SHALL give no name, and the row SHALL be read as if it had none.

#### Scenario: A reader's name

- **WHEN** reader `u_a`'s document holds a row with `"id": "m1"` and `"author_name": "Imani"`
- **THEN** the row's author id is `u_a` and its author name is `Imani`

#### Scenario: A row with no name

- **WHEN** a row has no `author_name`, or it is null or empty
- **THEN** the row has an author id and no author name

#### Scenario: A name that is not text

- **WHEN** a row's `author_name` is a number, true, false, a list or an object
- **THEN** the row is read with no author name, is not skipped, and the read's completeness does not change

#### Scenario: A name that breaks the rule

- **WHEN** a row's `author_name` is 101 characters, or holds a newline
- **THEN** the row is read with no author name and is not skipped

### Requirement: Author keys in a row never set its author

`pull` SHALL ignore a row's `author_id` and `author` keys, of any type, and SHALL give the row the author id of its document whatever they hold. They SHALL never become fields or make the adapter skip the row.

#### Scenario: A row that claims another reader's name and id

- **WHEN** reader `u_b`'s document holds a row with `"id": "m1"`, `"author_name": "Imani"`, `"author_id": "u_a"` and `"author": {"id": "u_a"}`, and `Imani` is the name reader `u_a` uses
- **THEN** the row's id is `u_b-m1`, its author id is `u_b`, its author name is `Imani`, and its fields hold none of the three keys
