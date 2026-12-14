# row-merge Specification

## Purpose

`sitesync pull` merges rows that one host returned into the rows git holds, so that a hostile or failed read cannot lose, forge or leak reader data.

## Requirements

### Requirement: The core stamps the origin

`pull` SHALL stamp every row it adds with the host given by `--from`, whatever the row claims, and SHALL leave every other host's rows unchanged.

#### Scenario: A row claims another host

- **WHEN** a rows file from `claude` holds a row with `"host": "chatgpt"`
- **THEN** the row is written with host `claude` and id `claude:<id>`

### Requirement: Append and state merges

For an `append` collection, `pull` SHALL add only rows git lacks. For a `state` collection, `pull` SHALL replace that host's rows only when the read says it is complete.

#### Scenario: Pulling twice

- **WHEN** the same rows file is pulled twice
- **THEN** the second pull writes nothing and the file is byte-identical

#### Scenario: A state read that is not complete

- **WHEN** a `state` collection is pulled without `--complete` or `"complete": true`
- **THEN** `pull` exits non-zero and writes nothing

### Requirement: Removal guard

`pull` SHALL refuse, unless given `--allow-removal`, an empty read of a host that held rows, and a read that removes more than one row and more than half of the host's rows.

#### Scenario: Empty read

- **WHEN** a complete, empty read arrives for a host that holds rows
- **THEN** `pull` exits non-zero, names `--allow-removal`, and writes nothing

#### Scenario: One row of a small collection

- **WHEN** a host held one row and a complete read returns a different row
- **THEN** the old row is removed and the new one added

### Requirement: Only declared, checked fields reach git

`pull` SHALL keep only declared fields and the origin, author and time keys, SHALL skip a row that breaks a field's rules or holds a control character, and SHALL mask email addresses in text.

#### Scenario: An email in a comment

- **WHEN** a row's text holds an email address
- **THEN** the written text holds `[email removed]` in its place

### Requirement: Paths come only from checked names

`pull` SHALL refuse a collection or host name outside lowercase letters, digits, `-` and `_`, and SHALL refuse a symbolic link where the data folder or a rows file belongs.

#### Scenario: A collection shaped like a path

- **WHEN** `--collection ../../etc/passwd` is given
- **THEN** `pull` exits non-zero and writes no file
