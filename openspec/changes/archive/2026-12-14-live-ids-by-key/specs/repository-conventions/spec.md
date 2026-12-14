# Delta for repository-conventions

## MODIFIED Requirements

### Requirement: Live ids are collected outside the repository

The `live-ids:add` task SHALL append to the live-id list every id it finds in the given record files and JSON files, once each, and SHALL write nothing inside the repository. It SHALL find an id by its shape and by its key. In a record file it SHALL take every string under `host_id` or `address`, whatever its shape. It SHALL skip GitHub Pages addresses and host ids, which are public.

#### Scenario: A record names a Claude copy

- **WHEN** `live-ids:add` reads a record whose `host_id` is an artifact slug
- **THEN** the list holds that slug once, however many times the task runs

#### Scenario: A record names a Pages copy

- **WHEN** `live-ids:add` reads a record of a GitHub Pages copy
- **THEN** the list does not gain its address or host id

### Requirement: Fixtures come from redacted tool results

`fixtures:redact IN OUT` SHALL replace every listed live id, every value with a real-id shape, and every id that `live-ids:add` would take by key, with a fake id that depends only on the original, and SHALL write nothing when a listed, real-shaped or keyed id would survive in the output.

#### Scenario: A tool result holds a live slug

- **WHEN** the input holds a listed artifact slug
- **THEN** the output holds a fake id in its place, and the same input always gives the same output

#### Scenario: A tool result holds keyed ids

- **WHEN** the input is a `list_artifacts` or `list_sites` result and the live-id list is empty
- **THEN** the output holds fake ids in place of its slugs, versions, Site id, host, version id and deployment id

#### Scenario: A listed id survives

- **WHEN** a listed id would remain in the output
- **THEN** the task exits non-zero and writes no output file

## ADDED Requirements

### Requirement: Live ids are found by key

The live-id tasks SHALL treat a JSON value as a live id when it sits under a key the Claude or ChatGPT adapter reads (`slug`, `version`, `base_version`, `host_id`, `project_id`, `version_id`, `deployment_id`, and the `id` of a Site, Site version or deployment) and has the form that key's ids take, at any depth and inside JSON held in a string.

#### Scenario: A recorded list_artifacts result

- **WHEN** `live-ids:add` reads a `list_artifacts` result whose artifacts carry a UUID `slug` and a `version`
- **THEN** the list gains each slug and each version

#### Scenario: A recorded list_sites result

- **WHEN** `live-ids:add` reads a `list_sites` or `list_site_versions` result
- **THEN** the list gains the Site's id, its host, and the version and deployment ids

#### Scenario: A keyed value without an id's form

- **WHEN** a JSON file holds a package `version` such as `0.1.0-alpha.1` or a `slug` such as `my-first-post`
- **THEN** the list does not gain it
