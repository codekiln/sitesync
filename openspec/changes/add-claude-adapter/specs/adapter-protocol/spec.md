# Spec Delta

## ADDED Requirements

### Requirement: A tool is either read or write

The core SHALL refuse an adapters file in which an adapter's `tools` lists the same tool under both `read` and `write`.

#### Scenario: A write tool also listed as a read tool

- **WHEN** an adapter's `tools` is `{"read": ["get_artifact", "publish_files"], "write": ["publish_files"]}`
- **THEN** the core refuses the adapters file, names `publish_files`, starts no adapter, and exits 2
