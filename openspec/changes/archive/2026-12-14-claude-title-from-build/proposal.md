# Proposal

## Why

Claude keeps an artifact page's `<title>` equal to the artifact's title and rewrites `index.html` when they differ. When `SITESYNC_CLAUDE_TITLE` differs from the build's `<title>`, a publish succeeds, the host's `index.html` changes, and `apply`'s check after publishing fails with a digest mismatch and writes no record (issue #59).

## What Changes

- On `publish`, the Claude adapter reads the `<title>` of the staged build's `index.html` and refuses the request, before it asks for any tool call, when that title differs from the configured title (`SITESYNC_CLAUDE_TITLE`, default the site's name). The message names both titles.
- The adapter treats the page as hostile input: it reads a bounded prefix of `index.html`, decodes only character references, and refuses a page with no title, a title over 200 characters, a title holding markup, or a title holding a control or bidirectional formatting character.
- `docs/adapters.md` says the page's `<title>` must equal the artifact's title.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `claude-adapter`: a publish requires the build's page title to equal the configured title.

## Impact

`crates/sitesync-claude` (publish path and a new page-title reader), its tests, and `docs/adapters.md`. No change to the SDK or the protocol.
