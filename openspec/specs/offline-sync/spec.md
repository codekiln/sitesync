# offline-sync Specification

## Purpose

State the contract an offline-capable sitesync page keeps with its local store, its outbox and its host's row store, so that a reader's writes survive going offline, reloading and reconnecting without being lost, doubled or silently overwritten, and so that one conformance fixture can check any host against it.

## Requirements

### Requirement: Every write carries a mutation id chosen once

An offline-capable page SHALL give each write a mutation id when the reader makes it, before it is stored locally, and SHALL send that same id on every delivery attempt. For an `append` collection the mutation id SHALL be the row's id on its host.

#### Scenario: A message written offline

- **WHEN** a reader writes a message while the browser reports no network
- **THEN** the message is stored in the local outbox with a mutation id, and shows in the page marked as not yet sent

#### Scenario: A retry keeps the id

- **WHEN** the first delivery of a write times out and the page sends it again
- **THEN** the second attempt carries the same mutation id as the first

### Requirement: A host applies each mutation id at most once

A host's write endpoint SHALL treat a second delivery of a mutation id it already applied as success, SHALL leave the stored row as the first delivery left it, and SHALL answer with that row, so a page can remove the write from its outbox.

#### Scenario: Duplicate delivery

- **WHEN** the same write, with the same mutation id, reaches the host twice
- **THEN** the host holds one row, both answers report success, and a later `sitesync pull` from that copy adds one row to git

#### Scenario: A lost answer

- **WHEN** the host applies a write but its answer never reaches the page, and the page sends the write again after reconnecting
- **THEN** the host reports success without a second row, and the page removes the write from its outbox

### Requirement: The outbox survives a reload

The page SHALL keep unsent writes in durable browser storage, SHALL send them in the order the reader made them after a reload or a restart, and SHALL remove a write only after the host confirms it.

#### Scenario: Reload while offline

- **WHEN** a reader writes two messages offline, closes the tab, reopens the page offline and then reconnects
- **THEN** both messages show as not yet sent after the reopen, and both reach the host, in the order written, after the reconnect

### Requirement: One sender per account and device

When several tabs of the page are open for the same account in one browser, the page SHALL let only one tab send the outbox at a time, and SHALL tell the other tabs when a write is confirmed.

#### Scenario: Two tabs reconnect together

- **WHEN** two tabs hold the same outbox and the network returns
- **THEN** each write reaches the host once, and both tabs show it as sent

### Requirement: The page reads the host's rows after a cursor

A host SHALL return, for a collection and a cursor, the rows that changed after that cursor in the order it stored them, with a new cursor. A cursor SHALL come from the host's own sequence, never from the reader's clock, and SHALL name the store it belongs to, so a cursor from another store is refused.

#### Scenario: Catching up after a flight

- **WHEN** a page that last read collection `messages` at cursor C reconnects after other readers wrote 30 messages
- **THEN** one or more reads after C return exactly those 30 messages and a cursor after the last one

#### Scenario: The store was replaced

- **WHEN** a copy is published again to a new store, for example a new Claude artifact refilled with `plan --restore`, and a page presents a cursor from the old store
- **THEN** the host refuses the cursor, and the page reads the collection again from the start

### Requirement: A changed row is written against the version the reader saw

For a `state` collection, a write SHALL carry the host version of the row the reader last saw, or none for a new row. The host SHALL apply the write only when its row still has that version, and otherwise SHALL refuse it and return its current row.

#### Scenario: Two devices change one setting

- **WHEN** a reader changes a channel's topic on a laptop offline, the same reader changes it on a phone online, and the laptop reconnects
- **THEN** the host refuses the laptop's write and returns the phone's row, and no write replaces a version its writer never saw

### Requirement: A confirmed append row survives another device's write

A host SHALL keep every `append` row it confirmed, even when two devices of the same reader each read the reader's rows before either writes, and then each appends a row. A page SHALL NOT treat reading back its own row as proof the host kept it, unless the host adds an `append` row by itself or refuses a write made from rows that have since changed. A host that offers neither SHALL be reported as keeping this requirement only in part.

#### Scenario: Two devices append to one reader document

- **WHEN** devices A and B of one reader both read the reader's rows of an `append` collection, A appends row `a` and reads back, and then B appends row `b` and reads back
- **THEN** A's read-back holds `a`, B's read-back holds `b`, and the host holds both `a` and `b`

#### Scenario: A host that replaces the whole document

- **WHEN** the same sequence runs against a host that saves a reader's rows only by replacing the reader's whole document, with no atomic append and no conditional write
- **THEN** each device's read-back holds its own row, the host holds only `b`, and the conformance fixture records the case as a known limit of that host

### Requirement: A refused write is shown, never dropped

When the host refuses a write because the row changed, the page SHALL keep the reader's version, SHALL show it beside the host's current row, and SHALL let the reader send it again against the current version or discard it.

#### Scenario: Conflict recovery

- **WHEN** the laptop's write in "Two devices change one setting" is refused
- **THEN** the laptop shows both topics, and choosing its own sends a new write against the phone's version, which the host applies

### Requirement: Local data belongs to one account

The page SHALL keep each account's rows, outbox and cursors apart from every other account's and every other site's on the same origin, SHALL open only the signed-in account's data, and on sign-out SHALL delete that account's local data after offering to send or export any unsent writes.

#### Scenario: Sign-out with unsent writes

- **WHEN** a reader with two unsent messages signs out
- **THEN** the page offers to send them or save them to a file, and afterwards no row, outbox entry or cursor of that account remains in the browser's storage for the site

#### Scenario: Another account signs in

- **WHEN** a second account signs in on the same browser after the first signed out
- **THEN** the page shows none of the first account's rows or unsent writes

#### Scenario: Two sites on one origin

- **WHEN** two sitesync sites are published under one GitHub Pages address and a reader signs out of one
- **THEN** the other site's local data and cached files are unchanged

### Requirement: An upload is sent before the row that names it

A write whose row names an upload SHALL hold the file locally under its SHA-256, SHALL send the file before the row, and SHALL send the row only with the host's reference for that file. A second delivery of the same file SHALL not store a second copy.

#### Scenario: A photo sent offline

- **WHEN** a reader attaches a photo to a message offline and reconnects
- **THEN** the host stores the photo once, the message row names it, and no row reaches the host naming a file the host lacks

### Requirement: The app shell matches one build

The page's cached files SHALL all come from one build, named by that build's stamp, and a new build SHALL replace the cached files only after every file of the new build is cached. Removing an old build's cache SHALL leave every other site's caches alone.

#### Scenario: Opening the app offline after an update

- **WHEN** a new build was published while the reader's browser held the old one, and the reader opens the app offline
- **THEN** the page loads entirely from the old build, never mixing files from two builds

### Requirement: An offline write reaches git only through its host

An offline write SHALL reach git only after its host stored it and a `sitesync pull` from that copy read it, under the row merge's existing rules, so its origin is the copy that received it.

#### Scenario: A write that never reached the host

- **WHEN** a write is still in a reader's outbox when `sitesync pull` runs
- **THEN** the pull neither sees nor writes it, and a later pull after delivery adds it once
