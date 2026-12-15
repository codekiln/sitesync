# Proposal

## Why

A publish through the ChatGPT Sites or Claude artifact adapter reads the copy's status twice before its first write: once for `apply`'s own check against the plan, and again inside the adapter's `publish`, which checks the copy against the plan's `from` digest. Nothing is written between the two reads. Each read costs agent rounds, so the first read adds about a fifth to the cost of a publish (issue #69).

## What Changes

- An adapter's `describe` answer may hold `"checks_from": true`. It promises that `publish` reads the copy before its first write, refuses when the copy shows neither `from` nor the request's `digest`, and writes nothing when the copy already shows `digest`.
- For a `publish` step whose adapter says `checks_from: true`, `apply` sends `publish` without asking for `status` first. The check closest to the first write is the adapter's own.
- `apply` still asks for `status` first for a `record` step, for an adapter that does not say `checks_from`, and when `resume` restarts a step whose write call has no saved result.
- `apply` still writes a record only after a `status` read after the publish shows the planned digest.
- The Claude and ChatGPT adapters say `checks_from: true`, and their `publish` writes nothing and answers the copy's address and host id when the copy already shows the request's digest.
- The GitHub Pages adapter is unchanged: it does not say `checks_from`, so `apply` reads its status first as before.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `adapter-protocol`: `describe` may say that `publish` checks the copy against `from` itself.
- `copy-publish`: `apply` skips its own status read before a publish through such an adapter.
- `claude-adapter`: says `checks_from`, and a publish to an artifact that already shows the build writes nothing.
- `chatgpt-adapter`: says `checks_from`, and a publish to a Site that already shows the build writes nothing.

## Impact

`crates/sitesync-sdk` (`protocol` parses the new key, `publish` skips the read), `crates/sitesync-claude` and `crates/sitesync-chatgpt` (describe and publish), their tests, and `docs/adapters.md`. No change to `crates/sitesync-pages`. Adapters that do not send the key behave as before.
