# Spec Delta

## ADDED Requirements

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
