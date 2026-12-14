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
