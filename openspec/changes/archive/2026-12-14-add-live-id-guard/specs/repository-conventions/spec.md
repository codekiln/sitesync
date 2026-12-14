## ADDED Requirements

### Requirement: Live ids stay out of commits

Where the person's live-id list exists, the git hooks SHALL refuse a commit whose staged text or message holds any id on the list, matching each id as literal text. Where the list does not exist, the hooks SHALL skip the check and say so.

#### Scenario: A staged file holds a listed id

- **WHEN** a staged file's content holds an id from the live-id list
- **THEN** the commit stops and names the file and line, without printing the id

#### Scenario: A commit message holds a listed id

- **WHEN** the commit message holds an id from the live-id list
- **THEN** the commit stops

#### Scenario: An id holds regular-expression characters

- **WHEN** a listed id holds characters such as `.`, `*` or `[`
- **THEN** the hook matches only that exact text

#### Scenario: No list on this machine

- **WHEN** the live-id list does not exist
- **THEN** the hook prints a note and lets the commit continue

### Requirement: Live ids are collected outside the repository

The `live-ids:add` task SHALL append to the live-id list every id it finds in the given record files and JSON files, once each, and SHALL write nothing inside the repository. It SHALL skip GitHub Pages addresses and host ids, which are public.

#### Scenario: A record names a Claude copy

- **WHEN** `live-ids:add` reads a record whose `host_id` is an artifact slug
- **THEN** the list holds that slug once, however many times the task runs

#### Scenario: A record names a Pages copy

- **WHEN** `live-ids:add` reads a record of a GitHub Pages copy
- **THEN** the list does not gain its address or host id

### Requirement: Fixtures come from redacted tool results

`fixtures:redact IN OUT` SHALL replace every listed live id and every value with a real-id shape with a fake id that depends only on the original, and SHALL write nothing when a listed id would survive in the output.

#### Scenario: A tool result holds a live slug

- **WHEN** the input holds a listed artifact slug
- **THEN** the output holds a fake id in its place, and the same input always gives the same output

#### Scenario: A listed id survives

- **WHEN** a listed id would remain in the output
- **THEN** the task exits non-zero and writes no output file

### Requirement: CI refuses real-shaped ids

`mise run ci` SHALL fail when a tracked file holds a realistic artifact slug, a ChatGPT project or version id, or a host under `chatgpt.site`, unless the value is on the fake-id allowlist or is marked fake by its own text.

#### Scenario: A fixture holds a realistic slug

- **WHEN** a tracked file holds a 22-character slug of mixed letters and digits that is not on the allowlist
- **THEN** the shape check exits non-zero and names the file and line

#### Scenario: A fixture uses an allowlisted fake

- **WHEN** a tracked file holds only ids from the allowlist or ids marked fake
- **THEN** the shape check exits zero

### Requirement: Tool results enter only through redaction

The agent instructions SHALL say that live runs happen outside this repository and that a tool result enters it only through `fixtures:redact`.

#### Scenario: An agent records a live tool result

- **WHEN** an agent wants a live tool result as a test fixture
- **THEN** the instructions direct it to run `fixtures:redact` and commit only the output
