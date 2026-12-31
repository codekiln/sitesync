# claude-row-writer Specification

## Purpose

How the browser module saves a reader's own row in a Claude artifact's database, in the `readers/<reader id>` document that `pull --from claude` reads, when it may do so, and what it refuses to write.

## Requirements

### Requirement: The writer is off on published copies

The browser module SHALL give a page no reader-document writer unless the environment it was made with turns the writer on. The module that pages import SHALL never turn it on, and no tag, manifest key, stored value or reader action SHALL turn it on. The writer SHALL also be absent on any host other than a Claude artifact and for a collection the copy cannot `write`.

#### Scenario: A published Claude copy

- **WHEN** a page on a Claude copy whose collection's access is `write` asks for the writer through the module pages import
- **THEN** it gets none, and the page keeps its rows as it did before

#### Scenario: A test environment

- **WHEN** a test makes the module with the writer turned on, on a Claude copy whose collection's access is `write`, and the artifact serves the database and the viewer's id
- **THEN** the page gets a writer for that collection

#### Scenario: Another host or access

- **WHEN** the writer is turned on but the copy is not a Claude artifact, or the collection's access is not `write`
- **THEN** the page gets no writer

### Requirement: The writer touches only the reader's own document

The writer SHALL read and write only `readers/<id>`, where `<id>` is the id the artifact gives the viewer. It SHALL give no writer when that id is missing or is not letters, digits and `_` (at most 64), and SHALL never build a path from a row, a document or the page's input.

#### Scenario: A viewer with no id

- **WHEN** the artifact gives the viewer no id
- **THEN** the page gets no writer and no document is read

#### Scenario: A row that names another reader

- **WHEN** the page writes a row whose fields or id name another reader's id
- **THEN** only `readers/<own id>` is read and written

### Requirement: A saved row joins the reader's list by its id

The writer SHALL take a row id from the page, of letters, digits, `_` and `-` (at most 64), and SHALL store the row as the manifest's declared fields, `_schema` and that id. An `append` row whose id the list already holds SHALL cause no write. A `state` row SHALL replace the row with the same id. Every other row and every other key of the document SHALL stay as read.

#### Scenario: The first row

- **WHEN** the reader's document does not exist and the page writes row `m-1`
- **THEN** the document is written holding only the collection's list with row `m-1`

#### Scenario: Existing rows and other collections

- **WHEN** the document holds rows in this collection and a list in another collection, and the page writes a new row
- **THEN** the written document holds every row it held before, the other collection unchanged, and the new row last

#### Scenario: A retry

- **WHEN** the page writes an `append` row with an id the document already holds, such as after a write whose answer was lost
- **THEN** nothing is written and the list holds that id once

#### Scenario: A row id the writer does not accept

- **WHEN** the page gives no row id, or one with a `/` or longer than 64 characters
- **THEN** the writer refuses with nothing read or written

### Requirement: The writer refuses a document it cannot read safely

The writer SHALL write nothing when the read is not confirmed by the store, when the document's body is not an object, when the collection's value is not a list, or when the list holds a row that is not an object, has no acceptable id, or repeats an id. It SHALL also write nothing when the written document would exceed 256 KiB.

#### Scenario: A read from the cache

- **WHEN** the read answers with a copy the store has not confirmed
- **THEN** the writer refuses with `unavailable` and nothing is written

#### Scenario: A hostile document

- **WHEN** the reader's document holds the collection as text, or a row without an id, or two rows with one id
- **THEN** the writer refuses with `failed`, nothing is written, and the document stays as it was

#### Scenario: A document grown too large

- **WHEN** adding the row would make the document larger than 256 KiB
- **THEN** the writer refuses with `too_large` and nothing is written

### Requirement: A rejected write is reported

The writer SHALL report a read or write the store rejects as a failed call with one of the module's codes, keeping none of the host's text, and SHALL make one write at a time to the reader's document. A later write with the same row id SHALL be harmless.

#### Scenario: The store refuses the write

- **WHEN** the store rejects the write
- **THEN** the page's call fails with `failed`, or `not_granted` when the store says so, and a second call with the same row id writes the row once

### Requirement: The whole-document write's limits are stated

The documentation SHALL say that the write replaces the whole document and is last-writer-wins, that two devices of one reader saving at once can lose a row, that the writer was checked only against a stand-in built from the runtime's type definitions and through `pull` with recorded fake-id results, and that no live artifact has run it.

#### Scenario: A reader of the adapter guide

- **WHEN** someone reads how a page saves a row on a Claude artifact
- **THEN** the guide names the last-writer-wins write, the row two devices can lose, why the writer is off on published copies, and what has and has not been verified
