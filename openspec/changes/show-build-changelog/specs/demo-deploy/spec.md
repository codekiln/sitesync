## ADDED Requirements

### Requirement: The deploy stamps each build

`sitesync-live deploy`, behind `mise run demo:deploy`, SHALL build each copy with `site:build --stamp sitesync`, so every demo copy it publishes carries its version, commit and changelog. A checkout the stamp refuses, such as a shallow clone, SHALL stop the deploy with the stamp's message.

#### Scenario: A Claude copy

- **WHEN** the deploy builds a demo's Claude copy
- **THEN** it runs `mise run site:build` with `--stamp sitesync` among its arguments
