## MODIFIED Requirements

### Requirement: Only declared, checked fields reach git

`pull` SHALL keep only declared fields and the origin, author and time keys, SHALL skip a row that breaks a field's rules or holds a control character outside its author name, and SHALL mask email addresses in text. It SHALL check a text field's `max` and `pattern` against the text as stored, after the mask, so every rows file `pull` writes passes `check`.

#### Scenario: An email in a comment

- **WHEN** a row's text holds an email address
- **THEN** the written text holds `[email removed]` in its place

#### Scenario: The mask would push a text past its maximum

- **WHEN** a row's text is at its field's `max` and holds an email address, so the masked text would be longer than `max`
- **THEN** `pull` skips the row with the reason that the field is longer than `max`, and `check` passes on the file `pull` wrote

## ADDED Requirements

### Requirement: An author name is short, plain text

`pull` SHALL trim a row's `author_name` and keep it only when it is text of at most 100 characters (Unicode code points) holding no control character, bidirectional formatting character, U+2028, U+2029, U+200B, U+2060 or U+FEFF, and no email address. Otherwise it SHALL keep the row with no author name. The rule SHALL apply to every host and to rows files. `check` SHALL report a row in `data/` whose name breaks it.

#### Scenario: An oversized name

- **WHEN** a pulled row's `author_name` is 101 characters
- **THEN** the row is written with no author name, and `check` passes on the file

#### Scenario: A name at the limit

- **WHEN** a pulled row's `author_name` is 100 characters of 3-byte letters, with a space at each end
- **THEN** the row is written with the 100 characters as its author name

#### Scenario: A name with a control or formatting character

- **WHEN** a pulled row's `author_name` holds a tab, an escape character, U+202E or U+2028
- **THEN** the row is written with no author name

#### Scenario: A name with markup

- **WHEN** a pulled row's `author_name` is `<img src=x onerror=alert(1)>`
- **THEN** the rows file holds the name as text, with no raw `<` or `>`

#### Scenario: A name that holds an email address

- **WHEN** a pulled row's `author_name` is `sam@example.org`
- **THEN** the row is written with no author name

#### Scenario: A hand-edited name in git

- **WHEN** a row in `data/` has an `author_name` of 101 characters, or one holding a tab
- **THEN** `check` reports the row
