# release Specification

## Purpose

Let a person download sitesync's programs from a tagged GitHub release, check that each archive is unchanged and was built from this repository at the tagged commit, and pin a version, with releases cut from the maintainer's machine and no repository secret.

## Requirements

### Requirement: One version for every crate

Every crate in the workspace SHALL share one version, and a release SHALL have one tag, `v<version>`, on the commit whose `Cargo.toml` holds that version. Every program in a release SHALL print that version for `--version`.

#### Scenario: The programs report the release version

- **WHEN** a person installs the programs from release `v0.2.0`
- **THEN** `sitesync --version` prints `sitesync 0.2.0`

### Requirement: The next version comes from commit titles

The release pull request SHALL raise the version from the Conventional Commit titles merged since the last tag: before `1.0.0`, a `feat` or a breaking change raises the minor version and a `fix` raises the patch version. Commits of other types SHALL raise no version on their own, and SHALL not appear in the changelog. The release pull request SHALL update `CHANGELOG.md` with the commits it releases.

#### Scenario: A feature after a release

- **WHEN** `main` holds `v0.1.0` and one later commit titled `✨ feat(sdk): read a new key`
- **THEN** the release pull request proposes `0.2.0` and lists that commit under "Added" in `CHANGELOG.md`

#### Scenario: Only documentation since the last release

- **WHEN** every commit since `v0.1.0` is a `docs` or `chore` commit
- **THEN** no release pull request is opened

### Requirement: A release needs no repository secret

Preparing and tagging a release SHALL use the GitHub sign-in of the person running the release tasks, and SHALL need no repository secret and no change to repository settings. The release pull request SHALL run the same CI as any other pull request.

#### Scenario: CI runs on the release pull request

- **WHEN** the maintainer runs `mise run release:prepare`
- **THEN** the release pull request is opened from the maintainer's account and its CI checks run

### Requirement: Tagging is a separate step after the merge

Merging the release pull request SHALL create no tag. The maintainer SHALL create the tag by running `mise run release:tag` on the merged commit, with the maintainer's own GitHub sign-in, so the pushed tag starts the release workflow without a repository secret.

#### Scenario: The release pull request is merged

- **WHEN** the maintainer merges the release pull request for `0.2.0`
- **THEN** no `v0.2.0` tag exists until the maintainer runs `mise run release:tag`, which pushes it and waits for the release workflow

### Requirement: Tagging refuses a stale checkout

`mise run release:tag` SHALL refuse, creating no tag, when local `main` differs from `origin/main` or the working tree has changes. It SHALL create no tag when the version in `Cargo.toml` already has one.

#### Scenario: Local main is behind

- **WHEN** `origin/main` has a commit that local `main` lacks
- **THEN** `release:tag` exits non-zero, names the difference, and creates no tag

### Requirement: A tag publishes checked binaries

A pushed release tag SHALL start a release build that first runs every check `mise run ci` runs, and SHALL publish nothing when a check fails.

#### Scenario: A check fails on the tagged commit

- **WHEN** a test fails on the commit a release tag names
- **THEN** no GitHub Release is published for that tag

### Requirement: What a release holds

A published GitHub Release SHALL hold, for each target, an archive of `sitesync`, `sitesync-pages`, `sitesync-claude`, `sitesync-chatgpt`, `sitesync-s3` and `sitesync-live`, with a SHA-256 checksum and a GitHub build attestation for each archive. The targets SHALL be macOS on Apple silicon and Intel, Linux on x86-64 and ARM64, and Windows on x86-64. `sitesync-live` SHALL have no Windows archive, since it keeps its records private with Unix file modes. No archive SHALL hold a test program.

#### Scenario: A person checks a downloaded archive

- **WHEN** a person downloads an archive from a release and runs `gh attestation verify` on it with `--repo codekiln/sitesync`
- **THEN** the attestation names this repository's release workflow and the tagged commit

#### Scenario: Test programs stay out

- **WHEN** a release is published
- **THEN** no archive holds `sitesync-fake-adapter`, `sitesync-fake-store`, `sitesync-live-test-pages` or `sitesync-live-test-adapter`

### Requirement: Two builds of one commit are identical on Linux

Two release builds of the same commit for `x86_64-unknown-linux-gnu`, run in different folders, SHALL produce programs with the same SHA-256. CI SHALL check this on every pull request that changes a build input and on every release tag, and SHALL fail when any program differs.

#### Scenario: A build input makes the programs differ

- **WHEN** a pull request adds a build setting that writes the build folder's path into a program
- **THEN** the CI check that builds twice fails and names the program whose SHA-256 differs

#### Scenario: The published Linux programs match the check

- **WHEN** a release is published
- **THEN** each program in its `x86_64-unknown-linux-gnu` archives has the SHA-256 that the release run's identical-build check printed for it
