# Proposal

## Why

A live run against real accounts produces real ids: artifact slugs, Site hosts, project and version ids. Today only a person noticing stops one from reaching this public repository, and one nearly reached a commit in a test fixture.

## What Changes

- A list of live ids kept outside every repository, at `${XDG_CONFIG_HOME:-$HOME/.config}/sitesync/live-ids.txt`, and a mise task `live-ids:add` that reads record files and JSON tool results and appends the ids it finds.
- A lefthook pre-commit step and commit-msg step, `live-ids`, that refuse staged text or a commit message holding a listed id, and that skip with a note where the list does not exist.
- A mise task `fixtures:redact IN OUT` that turns a recorded tool result into a fixture by mapping each live or real-shaped id to a stable fake id, and refuses to write the fixture if a listed id survives.
- A shape check, `live-ids:scan`, run by `mise run ci`, that fails on a realistic artifact slug, a ChatGPT project or version id, or a host under `chatgpt.site` in any tracked file, outside an allowlist of fake ids kept in one file.
- An agent rule: live runs happen outside this repository, and a tool result enters it only through `fixtures:redact`.
- The one realistic-looking slug in the Claude adapter's tests becomes an obviously fake one.

## Capabilities

### New Capabilities

### Modified Capabilities

- `repository-conventions`: adds requirements for the live-id list, the commit hooks that read it, redacted fixtures, the CI shape check and the agent rule.

## Impact

- New mise tasks under `.mise/tasks/live-ids/` and `.mise/tasks/fixtures/`, a shared script and the fake-id allowlist under `.mise/lib/`.
- `lefthook.yml`, `.mise/tasks/ci`, `.rulesync/rules/overview.md` and the generated `AGENTS.md`, `docs/security.md`.
- No change to the SDK, the CLI or any adapter's behavior. The core still writes nothing outside the site; the live harness (issue #45) and the mise task add ids to the list.
