# Proposal

## Why

`mise run live-ids:add` finds a Claude artifact only by the id in its `claude.ai/artifact/` address. The connector's own `slug` is a UUID and its `version` has the form `<digits>-<hex>`; neither has a real-id shape, so a recorded `get_artifact` or `list_artifacts` result adds nothing to the live-id list, though the slug is what a record's `host_id` holds. The same gap applies to ChatGPT Sites ids that lack the `appg` prefix.

## What Changes

- `live-ids:add` also takes the ids under the keys the Claude and ChatGPT adapters read, from any JSON file: `slug`, `version`, `base_version`, `host_id`, `project_id`, `version_id`, `deployment_id`, and the `id` of a Site, Site version or deployment. A value counts only when it has the form that key's ids take, so a package's `version` or a post's `slug` is not added.
- It reads JSON inside a string, as an MCP tool result's text block holds it, and several JSON documents in one file.
- In a `records/*.json` file it takes every string under `host_id` or `address`, whatever the value's shape. GitHub Pages ids are still skipped.
- `fixtures:redact` replaces the same keyed ids, and refuses to write a fixture in which one survives.
- `live-ids:test` feeds made-up recorded `list_artifacts` and `list_sites` results and shows their slugs, versions and ids added and redacted.

## Capabilities

### New Capabilities

### Modified Capabilities

- `repository-conventions`: the live-id collection and redaction requirements take ids by key as well as by shape.

## Impact

- `.mise/lib/live-ids.sh`, a new `.mise/lib/keyed-ids.pl`, `.mise/tasks/live-ids/add`, `.mise/tasks/live-ids/test`, `.mise/tasks/fixtures/redact`.
- `docs/security.md`.
- No change to the SDK, the CLI or any adapter.
