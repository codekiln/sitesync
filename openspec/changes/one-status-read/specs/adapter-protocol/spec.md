# Spec Delta

## ADDED Requirements

### Requirement: An adapter may check the plan's from itself

The core SHALL accept `checks_from` in a `describe` answer only as `true` or `false`, and SHALL read a missing key as `false`. An adapter that says `checks_from: true` SHALL, in `publish`, read the copy before its first write, answer `ok:false` with no write when the copy shows neither `from` nor `digest`, write nothing when the copy already shows `digest`, and, when `record` is null, find an earlier copy the way `status` does and never create a second one.

#### Scenario: A describe answer with a malformed checks_from

- **WHEN** an adapter answers `describe` with `"checks_from":"yes"`
- **THEN** the core refuses the answer, publishes nothing, and exits 2

#### Scenario: An adapter that predates checks_from

- **WHEN** an adapter's `describe` answer has no `checks_from` key
- **THEN** the core treats the adapter as one that does not check `from`
