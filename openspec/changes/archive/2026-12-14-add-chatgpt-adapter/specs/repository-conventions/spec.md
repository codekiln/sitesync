# Spec Delta

## MODIFIED Requirements

### Requirement: Dependency tree holds only the workspace

The CI check SHALL fail when the resolved dependency tree lists any package other than the workspace's own crates.

#### Scenario: A crate is added

- **WHEN** a pull request adds a crate to any workspace member's dependencies
- **THEN** `mise run deps:check` exits non-zero and prints the allowed and actual package lists

#### Scenario: No crate is added

- **WHEN** the dependency tree lists only `sitesync`, `sitesync-agent-step`, `sitesync-chatgpt`, `sitesync-claude`, `sitesync-pages` and `sitesync-sdk`
- **THEN** `mise run deps:check` exits zero
