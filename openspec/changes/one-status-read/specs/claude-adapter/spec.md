# Spec Delta

## MODIFIED Requirements

### Requirement: Publish is conditional

`publish` SHALL check that the staged folder still has the request's digest, SHALL read the artifact again and refuse when its digest is neither the request's `from` nor its `digest`, and, when its digest is `from`, SHALL then ask for one `publish_files` call that names every staged file by absolute path, with the version it read as `base_version` and `mode: "replace"`.

#### Scenario: Someone published after the plan

- **WHEN** the artifact's digest when `publish` reads it differs from both `from` and the request's `digest`
- **THEN** the adapter answers `ok:false` and asks for no write call

#### Scenario: The staging folder changed

- **WHEN** a staged file's bytes differ from those the request's digest covers
- **THEN** the adapter answers `ok:false` and asks for no call

## ADDED Requirements

### Requirement: A publish checks the plan itself

The adapter's `describe` answer SHALL say `checks_from: true`. When the artifact's digest that `publish` reads is the request's `digest`, `publish` SHALL ask for no write call and SHALL answer the artifact's address and slug.

#### Scenario: The artifact already shows the build

- **WHEN** the artifact's digest when `publish` reads it is the request's `digest`
- **THEN** the adapter answers `ok:true` with the artifact's address and slug and asks for no write call

#### Scenario: No record, and an artifact with the title

- **WHEN** a request has no record, `SITESYNC_CLAUDE_SLUG` is not set, and an artifact has the configured title, even one that shows the request's `digest`
- **THEN** `publish` answers `ok:false` and asks for no write call, so `plan` then `apply` writes the record through a `record` step
