# Spec Delta

## Purpose

How a page on a ChatGPT Site saves a reader's row through its outbox to the Site's Worker route, how that route binds each row to the writer the host signed in and limits who reads it, and when the page's writer may be on.

## ADDED Requirements

### Requirement: The writer is off on published copies

The browser module SHALL give a ChatGPT row writer only in an environment built with `hostRowWrites` set to `true`. The module the pages import SHALL never set it, and no tag, manifest key or reader setting SHALL turn it on. Without it, asking for a writer SHALL make no request to the Site.

#### Scenario: A published copy asks for a writer

- **WHEN** a page on a published ChatGPT copy asks for a writer for a collection it can write
- **THEN** it gets none, makes no request to the Site, and keeps its rows in memory

#### Scenario: The chat build ships no write route

- **WHEN** the chat demo's ChatGPT copy is built
- **THEN** the build is a static Sites project with no Worker

### Requirement: Each row belongs to the writer the host signed in

The route SHALL take the writer only from the host's sign-in header, never from the request body or any value the reader controls, and SHALL store it as the row's author. A writer SHALL change only rows that writer wrote.

#### Scenario: Two distinct writes

- **WHEN** a reader's page sends two writes with different mutation ids
- **THEN** the Site holds two rows, each with that reader as author

#### Scenario: A reader changes another reader's state row

- **WHEN** a reader sends a `state` write for a row another reader wrote, naming its current version
- **THEN** the route refuses it with a conflict and the row is unchanged

### Requirement: A repeated mutation id is found only among its writer's own

The route SHALL apply each mutation id at most once per writer. A repeat from the same writer SHALL answer success with the row as the first delivery left it. The same id from another writer SHALL find none of the first writer's rows, SHALL write nothing, and SHALL not show the first writer's row in a private collection.

#### Scenario: The same mutation id twice

- **WHEN** a reader's write is delivered twice with one mutation id
- **THEN** the Site holds one row and the second answer says it was already applied

#### Scenario: A retry after a lost answer

- **WHEN** a write reaches the Site, its answer is lost, and the outbox sends it again
- **THEN** the Site holds one row and the outbox removes the write

#### Scenario: Another reader replays a mutation id

- **WHEN** a second reader sends a write with the first reader's mutation id in a private collection
- **THEN** the route refuses it, shows no row, and the Site holds only the first reader's row

### Requirement: A reader reads only what the collection's sharing allows

The route SHALL answer reads only for a signed-in reader. A collection SHALL be shared unless the manifest keeps it private: in a site with `data`, a collection without `publish: true`. In a private collection a reader SHALL read only their own rows.

#### Scenario: A read without sign-in

- **WHEN** a request without the host's sign-in reads a collection
- **THEN** the route refuses it with `401` and answers no rows

#### Scenario: A private collection

- **WHEN** two readers have written rows of a private collection and one reads it
- **THEN** that reader gets only their own rows

### Requirement: The page's account is opaque

The route SHALL answer a signed-in reader's account request with an id derived from the store and the reader, not the host's id, and SHALL mark the answer not to be cached. The page SHALL name its outbox by that id.

#### Scenario: The account answer

- **WHEN** a signed-in reader asks for their account
- **THEN** the answer holds only an opaque id, the same for each request by that reader and different for another reader, with `Cache-Control: no-store`

### Requirement: The route fails closed

The route SHALL refuse a write, a read or an account request without the host's identity (`401`) or without its database binding (`503`), before running any statement. The page SHALL get no writer when the Site gives no account. The route SHALL write nothing to a log.

#### Scenario: No identity

- **WHEN** a write arrives without the host's sign-in header
- **THEN** the route answers `401` and the database is untouched

#### Scenario: No database binding

- **WHEN** the Worker runs without its database binding
- **THEN** writes, reads and the account request answer `503`, and the page gets no writer

#### Scenario: Nothing reaches a log

- **WHEN** the route stores, repeats, refuses and reads writes
- **THEN** it writes nothing to the console

### Requirement: Rows the writer stored reach git once

Rows the page writer stored SHALL be rows `pull --from chatgpt` reads: each arrives once, with id `chatgpt:<mutation id>`, from the ChatGPT copy, with its writer as author, and a second pull changes nothing.

#### Scenario: Pull a recorded table

- **WHEN** `pull` reads a recorded result holding the rows two readers' pages stored
- **THEN** each row is in git once with host `chatgpt` and its writer as author, and a second pull leaves git unchanged
