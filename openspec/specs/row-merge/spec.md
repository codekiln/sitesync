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

`pull` SHALL keep only declared fields and the origin, author and time keys, SHALL skip a row that breaks a field's rules or holds a control character, and SHALL mask email addresses in text. It SHALL check a text field's `max` and `pattern` against the text as stored, after the mask, so every rows file `pull` writes passes `check`.

#### Scenario: An email in a comment

- **WHEN** a row's text holds an email address
- **THEN** the written text holds `[email removed]` in its place

#### Scenario: The mask would push a text past its maximum

- **WHEN** a row's text is at its field's `max` and holds an email address, so the masked text would be longer than `max`
- **THEN** `pull` skips the row with the reason that the field is longer than `max`, and `check` passes on the file `pull` wrote

### Requirement: Paths come only from checked names

`pull` SHALL refuse a collection or host name outside lowercase letters, digits, `-` and `_`, and SHALL refuse a symbolic link where the data folder or a rows file belongs.

#### Scenario: A collection shaped like a path

- **WHEN** `--collection ../../etc/passwd` is given
- **THEN** `pull` exits non-zero and writes no file

### Requirement: Pull through an adapter

`sitesync pull --from COPY` without a rows file SHALL read each collection the manifest lets reach git and gives `write` or `form` access on that copy, through the copy's adapter, gathering every page before merging once, and SHALL treat a read as complete only when the last answer has no cursor and says it is complete. It SHALL check every collection before changing any row file.

#### Scenario: Same rows by both routes

- **WHEN** the fake adapter returns the rows that a rows file holds
- **THEN** pulling through the adapter and pulling the file give byte-identical `data/` files

#### Scenario: State collection without a complete read

- **WHEN** the adapter ends a `state` collection's pull with `"complete": false`
- **THEN** `pull` changes nothing for that collection and says so

### Requirement: Pull refuses the default branch

Every `pull` SHALL refuse to run when the checkout is on the default branch.

#### Scenario: Pull on main

- **WHEN** `sitesync pull` runs on the default branch
- **THEN** it exits 2, writes nothing, and says to pull on a branch

#### Scenario: A repeated cursor

- **WHEN** an adapter returns the same cursor twice in one collection's pull
- **THEN** `pull` stops, changes no row file, and exits 2

#### Scenario: A copy that only links

- **WHEN** `ratings` gives `pages` a link to `chatgpt`, and `pull --from pages` runs
- **THEN** the `pages` adapter is never asked for `ratings`
