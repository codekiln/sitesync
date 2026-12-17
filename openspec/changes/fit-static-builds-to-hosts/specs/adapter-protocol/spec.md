## ADDED Requirements

### Requirement: Describe may report a host's size limits

The core SHALL accept, in a `describe` answer's `limits` object, only the keys `bytes`, `files`, `file_bytes` and `types`. `bytes`, `files` and `file_bytes` SHALL each be a positive integer: the most bytes in one copy, the most files in one copy, and the most bytes in one file. A missing key SHALL mean the adapter reports no limit of that kind. The core SHALL refuse any other key or value, publish nothing and exit 2.

#### Scenario: An adapter that reports its host's limits

- **WHEN** an adapter answers `describe` with `"limits":{"files":511,"file_bytes":23000000}`
- **THEN** the core accepts the answer and checks each build of that adapter's copies against those limits

#### Scenario: An adapter that predates these keys

- **WHEN** an adapter's `describe` answer holds `limits` with only `bytes`
- **THEN** the core checks only the copy's total bytes

### Requirement: Describe may report the file types a host serves

`limits.types` SHALL be a list of at most 200 distinct file extensions, each 1 to 16 lowercase ASCII letters or digits with no dot, or the empty string for a file with no extension. The core SHALL refuse any other list, publish nothing and exit 2.

#### Scenario: A malformed type list

- **WHEN** an adapter's `limits.types` holds `".html"`, `"HTML"`, a repeated name, or more than 200 names
- **THEN** the core refuses the answer, publishes nothing, and exits 2

### Requirement: Describe may report how a host finds a path

The core SHALL accept a `paths` key in a `describe` answer only as `"exact"`, when the host serves a file only at its own path, or `"pretty"`, when it also serves `x.html` for `x` and `x/index.html` for `x` and `x/`. It SHALL read a missing `paths` as `"pretty"`, and refuse any other value, publish nothing and exit 2.

#### Scenario: An unknown paths value

- **WHEN** an adapter answers `describe` with `"paths":"folders"`
- **THEN** the core refuses the answer, publishes nothing, and exits 2

#### Scenario: An adapter without paths

- **WHEN** an adapter's `describe` answer has no `paths` key
- **THEN** the core checks no link in that adapter's copies
