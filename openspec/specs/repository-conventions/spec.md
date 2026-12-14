# repository-conventions Specification

## Purpose

The rules every change to the sitesync repository passes before it merges: what the code may depend on, what text may enter a commit, and where agent instructions come from.

## Requirements

### Requirement: Dependency tree holds only the workspace

The CI check SHALL fail when the resolved dependency tree lists any package other than the workspace's own crates.

#### Scenario: A crate is added

- **WHEN** a pull request adds a crate to any workspace member's dependencies
- **THEN** `mise run deps:check` exits non-zero and prints the allowed and actual package lists

#### Scenario: No crate is added

- **WHEN** the dependency tree lists only `sitesync`, `sitesync-agent-step`, `sitesync-chatgpt`, `sitesync-claude`, `sitesync-pages` and `sitesync-sdk`
- **THEN** `mise run deps:check` exits zero

### Requirement: No unsafe code

Every crate in the workspace SHALL forbid unsafe code.

#### Scenario: Unsafe code is written

- **WHEN** any crate contains an `unsafe` block
- **THEN** the build fails

### Requirement: Reproducible toolchain

The repository SHALL pin the Rust compiler to one release and build with the committed lock file.

#### Scenario: CI builds

- **WHEN** CI runs the checks
- **THEN** it uses the compiler named in `rust-toolchain.toml` and passes `--locked` to Cargo

### Requirement: Identity scan before commit

Where the maintainer's identity scan is installed, the git hooks SHALL run it on staged files and on the commit message, and a match SHALL stop the commit.

#### Scenario: A staged file names a private identifier

- **WHEN** a staged file holds text the scan matches
- **THEN** the commit stops and names the file and line

#### Scenario: The scan is not installed

- **WHEN** a contributor's machine has no identity scan task
- **THEN** the hook skips the scan and the other checks still run

### Requirement: One source for agent instructions

Agent instruction files SHALL be generated from `.rulesync/`, and `CLAUDE.md` SHALL hold only the line `@AGENTS.md`.

#### Scenario: A generated file is edited by hand

- **WHEN** `AGENTS.md` or a generated skill differs from what its source produces
- **THEN** `mise run rulesync:check` exits non-zero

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
