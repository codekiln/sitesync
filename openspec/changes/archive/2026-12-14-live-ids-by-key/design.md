# Design

## Context

The live-id tasks share `.mise/lib/live-ids.sh`, which finds ids by shape with `grep`. The adapters read ids under fixed keys: the Claude adapter reads `slug`, `version` and sends `base_version`; the ChatGPT adapter reads `project_id`, `version_id`, `deployment_id`, and `id` in `list_sites`, `list_site_versions` and deployment results.

## Goals / Non-Goals

**Goals:** find keyed ids at any depth, inside JSON-in-a-string, and in files holding several documents; keep `add` and `redact` on one definition of the keys.

**Non-Goals:** changing the shape check `live-ids:scan`, which still looks at shapes only, since a keyed check over every tracked file would flag the adapters' own test data.

## Decisions

- **A Perl helper with JSON::PP.** Perl is already used by `fixtures:redact`, and JSON::PP ships with Perl, so no tool is added. A real parser finds a key at any depth and handles escaped strings, which a `grep` pattern does not. Considered: `jq`, which is not among the project's mise tools.
- **A form per key.** `slug` takes a UUID or a 22-character slug; `version` and `base_version` take a UUID or `<digits>-<hex>`; the ChatGPT keys and `host_id` take 8 to 200 characters of `[A-Za-z0-9_~.-]` holding a digit, the adapter's own id check. Generic keys such as `version` appear in many JSON files, and an added value blocks every commit that holds it, so a value without an id's form is left out.
- **`id` only in context.** `id` is common in rows; it counts only in an object that also holds `project_id`, `version_id`, `deployment_id`, `current_live_url` or `current_user_role`.
- **Fallback by pattern.** When a file is not JSON, the helper finds `"key":"value"` pairs, escaped or not, by pattern.

## Risks / Trade-offs

- [A real id under an unlisted key is missed] → the shape check and the person's list still apply; the key list sits in one file.
- [A keyed value also appears as ordinary text and is replaced] → values must be 8 or more characters and hold a digit.
