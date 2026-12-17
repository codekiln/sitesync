# Spec Delta

## ADDED Requirements

### Requirement: A Claude operation's arguments are checked

For a call that names a Claude operation, the core SHALL refuse the call, write no work order and exit 2 unless its `args` holds only `connector` and `builtin`, at least one, each an object, for a tool set the operation has, and unless `builtin` names the operation's action and only keys the operation takes, with an address on `https://claude.ai/artifact/`.

#### Scenario: A read operation that carries a write action

- **WHEN** an adapter answers `status` with a `read_artifact` call whose `builtin` arguments say `"action":"publish"`
- **THEN** the core refuses the call, writes no work order, and exits 2

#### Scenario: An operation with an unknown argument key

- **WHEN** an adapter asks for `list_rows` with `args` `{"connector":{…},"shell":{…}}`, or for `read_artifact_files` with `out_dir`
- **THEN** the core refuses the call and exits 2

#### Scenario: A publish that forces

- **WHEN** an adapter asks for `publish_artifact` with `force` or a file copied from another artifact
- **THEN** the core refuses the call and exits 2

### Requirement: A Claude write operation is always a write

The core SHALL treat `publish_artifact` and `declare_artifact_capabilities` as write operations wherever the adapters file lists them, and SHALL refuse one that the adapters file does not list under `write`.

#### Scenario: A write operation listed as read

- **WHEN** an adapters file lists `publish_artifact` under `read` and an adapter asks for it during `apply`
- **THEN** the core refuses the call and exits 2

### Requirement: Order show names each operation's tools

`sitesync order show` SHALL print, for each call that names a Claude operation, `tools`: its connector tool and its built-in tool and action, with `null` for a set that has none.

#### Scenario: Order show names the tools

- **WHEN** an order holds a `read_artifact` call
- **THEN** `sitesync order show` prints `"tools":{"builtin":{"action":"read","tool":"Artifact"},"connector":"get_artifact"}`
