# Spec Delta

## ADDED Requirements

### Requirement: Plan selected copies

`sitesync plan --copy COPY`, given once per copy, SHALL ask only those copies' adapters and digest only those copies' builds, and SHALL refuse a name that is not one of the site's copies.

#### Scenario: Only the Pages copy

- **WHEN** a site lists `claude`, `chatgpt` and `pages`, the adapters file has only `pages`, and `plan --copy pages` runs
- **THEN** `plan` asks only the `pages` adapter and writes a plan whose steps name only `pages`

#### Scenario: A name that is not a copy

- **WHEN** `plan --copy web` runs on a site without a `web` copy
- **THEN** `plan` exits 2 and starts no adapter
