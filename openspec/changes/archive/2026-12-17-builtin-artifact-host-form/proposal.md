# Proposal

## Why

Claude Code's built-in `Artifact` tool wraps a published `index.html` in a document skeleton: one fixed line before the staged file and `\n</body></html>` after it. The other files are stored unchanged. So after a built-in publish the artifact never shows the build's digest: the Claude adapter's confirming read refuses every built-in publish, and `status` reports a digest no build has, so every `plan` lists the copy again (issue #83).

## What Changes

- The Claude adapter knows the wrapper the built-in tool adds, as one constant. For the built-in tool set it computes the build's host form: the build with `index.html` replaced by the wrapper around the staged file. When the artifact's files show exactly the host form's digest, the adapter reports the build's digest. Any other files, including a page that only looks wrapped, are reported as their own digest, as before.
- `status` gets the build it is compared with. An adapter whose `describe` says `status_build: true` gets `dir` and `digest` in its `status` requests: a folder holding the build `plan` or `apply` compares with, and that build's digest. The Claude adapter says `status_build: true`. Other adapters get the same requests as before.
- The built-in publish compares the artifact with the host form before it writes, and its confirming read accepts the host form after it writes.
- A change to the wrapper fails safe: the artifact shows a digest that is neither the build's nor its host form's, so `plan` lists a publish and the confirming read refuses it with a message that names the wrapper.
- The connector tool set does not wrap the page, and its comparison does not change.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `adapter-protocol`: an adapter may ask, with `status_build`, for the build in its `status` requests.
- `claude-adapter`: with the built-in tools, `status` and `publish` compare the artifact with the build's host form.

## Impact

- `crates/sitesync-sdk`: `Describe` reads `status_build`; `plan` and `apply` send `dir` and `digest` in `status` to an adapter that asks.
- `crates/sitesync-agent-step`: a request reader that allows `dir` and `digest` in `status` for an adapter that asks; the default reader stays strict.
- `crates/sitesync-claude`: the wrapper constant, the host form, and its use in `status`, the check before a publish and the confirming read.
- `docs/adapters.md`: `status_build`, and how the Claude adapter compares a wrapped page.
- No new dependency; the standard library only.
