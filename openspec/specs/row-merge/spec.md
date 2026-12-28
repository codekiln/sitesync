# row-merge Specification

## Purpose

`sitesync pull` merges rows that one host returned into the rows git holds, so that a hostile or failed read cannot lose, forge or leak reader data.

## Requirements

### Requirement: The core stamps the origin

`pull` SHALL stamp every row it adds with the host given by `--from`, whatever the row claims. It SHALL leave unchanged every row it did not read from that host: rows written in git, and every other host's rows, including a row whose id on its own host is the same as a pulled row's.

#### Scenario: A row claims another host

- **WHEN** a rows file from `claude` holds a row with `"host": "chatgpt"`
- **THEN** the row is written with host `claude` and id `claude:<id>`

#### Scenario: A git row and two hosts with the same local id

- **WHEN** a `state` collection holds a row written in git, a row `claude:r1` and a row `chatgpt:r1`, and a complete pull from `claude` changes `r1`
- **THEN** only `claude:r1` changes, and the git row and `chatgpt:r1` are written exactly as they were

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

`pull` SHALL keep only declared fields and the origin, author and time keys, SHALL skip a row that breaks a field's rules or holds a control character outside its author name, and SHALL mask email addresses in text. It SHALL check a text field's `max` and `pattern` against the text as stored, after the mask, so every rows file `pull` writes passes `check`.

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

Every `pull` SHALL refuse to run when the checkout that holds the rows is on its default branch: the site's checkout, or for a site with `data` the data checkout, whose default branch comes from `--data-default-branch` or its `refs/remotes/origin/HEAD`.

#### Scenario: Pull on main

- **WHEN** `sitesync pull` runs on the default branch
- **THEN** it exits 2, writes nothing, and says to pull on a branch

#### Scenario: A repeated cursor

- **WHEN** an adapter returns the same cursor twice in one collection's pull
- **THEN** `pull` stops, changes no row file, and exits 2

#### Scenario: A copy that only links

- **WHEN** `ratings` gives `pages` a link to `chatgpt`, and `pull --from pages` runs
- **THEN** the `pages` adapter is never asked for `ratings`

#### Scenario: The data checkout is on its default branch

- **WHEN** a site has `data`, the site's checkout is on a feature branch, and the data checkout is on its default branch
- **THEN** `pull` exits 2, writes nothing, and says to pull on a branch of the data checkout

#### Scenario: The app checkout is on its default branch

- **WHEN** a site has `data`, the site's checkout is on its default branch, and the data checkout is on a branch
- **THEN** `pull` runs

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
