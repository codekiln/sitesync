# Spec Delta

## MODIFIED Requirements

### Requirement: The reader layout's database is declared when missing

After a publish, when the page declares no database, the adapter SHALL ask for `declare_capabilities` with the reader layout's rules and every capability the page already declares. A page that declares a database SHALL keep its declaration.

#### Scenario: A first publish

- **WHEN** `publish` has `from: null`, no artifact has the title, and the request's abilities are `{}`
- **THEN** the adapter asks for `publish_files` with the configured title and no slug, then for `declare_capabilities` with the version the publish returned, then answers the new artifact's URL and slug

#### Scenario: A page that declares its own database

- **WHEN** the page declares a database with rules of its own and its declared ability capabilities already equal the request's
- **THEN** a publish asks for no `declare_capabilities`

## ADDED Requirements

### Requirement: Describe lists the abilities the adapter serves

The adapter's `describe` answer SHALL hold `abilities` with exactly `ai`, `presence`, `speech`, `dictation`, `upload` and `connectors`.

#### Scenario: Describe lists the abilities

- **WHEN** the adapter receives `{"v":1,"op":"describe"}`
- **THEN** its answer's `abilities` holds exactly the six ability names

### Requirement: The manifest owns the ability capabilities

The adapter SHALL map `ai` to `sample`, `presence` to `room`, `speech` to `tts`, `dictation` to `dictation`, `upload` to `assets` and `connectors` to `mcp` with the request's servers and tools. The declaration it asks for SHALL hold exactly the mapped capabilities of the request, removing any of the six it does not map, and SHALL keep every other capability the page declares unchanged.

#### Scenario: A feature is removed

- **WHEN** the stored declaration holds `db`, `ui` and `sample`, and the request's abilities are `{}`
- **THEN** the adapter asks for `declare_capabilities` with `db` and `ui` and without `sample`

#### Scenario: Connectors are declared exactly

- **WHEN** the request's abilities are `{"connectors": {"servers": [{"server": "Calendar", "tools": ["list_events"]}]}}` and the stored `mcp` also lists `create_event`
- **THEN** the declaration's `mcp` holds only `Calendar` with only `list_events`

#### Scenario: No wider grants than the platform's defaults

- **WHEN** the request's abilities are `{"upload": {}, "presence": {}}`
- **THEN** the declaration holds `assets` and `room` with no contributor uploads and no open event topics

### Requirement: Declaring and publishing keep the conditional check

For an existing artifact whose declaration changes, the adapter SHALL check the artifact against `from` before any write, ask for `declare_capabilities` before `publish_files`, and give `publish_files` the version that the declare result returns as `base_version`. For a new artifact it SHALL publish first and declare after.

#### Scenario: An existing artifact gains ai

- **WHEN** the artifact shows the plan's `from` digest, its declaration has `db`, and the request's abilities are `{"ai": {}}`
- **THEN** the adapter asks for `declare_capabilities` with `db` and `sample`, then `publish_files` with the version from that result

#### Scenario: Someone published after the plan

- **WHEN** the artifact's digest differs from `from`
- **THEN** the adapter asks for no `declare_capabilities` and no `publish_files`, and answers `ok:false`

### Requirement: Status sees a declaration that differs from the request

`status` SHALL compare the stored declaration's ability capabilities with the request's `abilities`, and when they differ SHALL answer a digest that no build has, so `plan` lists a publish.

#### Scenario: A publish stopped before its declaration

- **WHEN** a first publish wrote the files and stopped before `declare_capabilities`, and the next `status` asks with `{"ai": {}}`
- **THEN** `status` answers a digest other than the build's, and `plan` lists a publish
