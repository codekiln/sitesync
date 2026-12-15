# Spec Delta

## MODIFIED Requirements

### Requirement: Dependency tree holds only the workspace

The CI check SHALL fail when the resolved dependency tree lists any package other than the workspace's own crates.

#### Scenario: A crate is added

- **WHEN** a pull request adds a crate to any workspace member's dependencies
- **THEN** `mise run deps:check` exits non-zero and prints the allowed and actual package lists

#### Scenario: No crate is added

- **WHEN** the dependency tree lists only `sitesync`, `sitesync-agent-step`, `sitesync-chatgpt`, `sitesync-claude`, `sitesync-live`, `sitesync-pages` and `sitesync-sdk`
- **THEN** `mise run deps:check` exits zero

## ADDED Requirements

### Requirement: CI runs nothing live

CI SHALL run no task that reaches a person's host account, and no workflow other than the Pages workflow SHALL hold a credential for a host.

#### Scenario: The CI task's dependencies

- **WHEN** `mise run ci` runs
- **THEN** it runs no `live:` or `demo:` task, and the `sitesync-live` tests use a stand-in `gh`, a local bare repository and recorded tool results with made-up ids
