# site-check Specification

## Purpose

`sitesync check` tells a site's owner, a pre-commit hook or CI whether a site's manifest and rows keep the model's rules, without a network or an adapter.

## Requirements

### Requirement: Every collection states what a reader can do on every copy

The manifest parser SHALL refuse a collection that says nothing about one of the site's copies, and SHALL refuse a `link` or `none` without a reason.

#### Scenario: A copy is missing

- **WHEN** a collection's `on` object names two of three copies
- **THEN** `check` exits non-zero and names the collection and the missing copy

#### Scenario: A link has no reason

- **WHEN** an access entry is `{"link": "claude"}` with no `reason`
- **THEN** `check` exits non-zero

### Requirement: Links lead to a copy where readers can write

The parser SHALL refuse a `link` to a copy whose access for the same collection is not `write`, and a `form` on a `state` collection.

#### Scenario: Link to a copy that cannot write

- **WHEN** the Pages copy links to a copy whose access is `none`
- **THEN** `check` exits non-zero

### Requirement: Rows keep their collection's rules

`check` SHALL report a row that holds an undeclared key, breaks a field's type, length or pattern, comes from a host that is not a copy or `git`, or appears twice, and a rows file that is not sorted and canonical.

#### Scenario: A hand-edited row breaks the manifest

- **WHEN** a row in `data/` holds a field the manifest does not declare
- **THEN** `check` prints a problem naming the row and exits 1

#### Scenario: A row written in git

- **WHEN** a row's host is `git` and its fields keep the rules
- **THEN** `check` accepts it

### Requirement: Collections kept on their host have no file

`check` SHALL report a rows file for a collection whose `reach` is `host`.

#### Scenario: A host-only collection has a file

- **WHEN** `data/presence.jsonl` exists and `presence` has `reach: host`
- **THEN** `check` reports it
