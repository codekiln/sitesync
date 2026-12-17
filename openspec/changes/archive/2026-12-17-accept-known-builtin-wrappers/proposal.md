# Proposal

## Why

Claude Code's built-in `Artifact` tool changed the document skeleton it stores a page in: the head now adds `viewport-fit=cover` and safe-area padding. The adapter compares a built-in copy only with the skeleton it knew before, so every built-in publish now fails its confirming read with "the page is neither the build nor its host form", and sitesync writes no record ([#129](https://github.com/codekiln/sitesync/issues/129)). A copy published before the change is still stored in the older skeleton.

## What Changes

- The adapter knows a list of the built-in tool's skeletons, newest first: the one observed on 2026-12-17 and the one observed in [#83](https://github.com/codekiln/sitesync/issues/83).
- A built-in copy shows the build when its files are the build's host form in any known skeleton. This holds for `status`, the listing-only `status` and the read that confirms a publish.
- A page inside a skeleton the adapter does not know still fails the confirming read, and the message names the file that lists the skeletons.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `claude-adapter`: a built-in publish is compared with the build's host form in each known skeleton.

## Impact

- `crates/sitesync-claude/src/host.rs`: the known skeletons and a host form for each.
- `crates/sitesync-claude/src/artifact.rs`: the listing-only `status`, the digest mapping and the confirming read.
- `docs/adapters.md`: the skeleton section.
