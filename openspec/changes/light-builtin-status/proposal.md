# Proposal

## Why

With Claude Code's built-in `Artifact` tool, every `status` reads the whole page with `read_artifact` and the text of small files again with `read_artifact_files`. For the demos that is about 50 KB in the agent's context per read, and a publish makes about three reads ([#82](https://github.com/codekiln/sitesync/issues/82), problem 2). Since `status` now receives the build it is compared with (`status_build`), the adapter can tell from the files listing alone whether the artifact shows that build.

## What Changes

- With a record and the build, `status` first asks only for `list_artifact_files`. When the built-in listing shows the build's host form, file for file, by path, size and 32-digit SHA-256 prefix, `status` answers from that listing, with the record's slug and the listing's declaration.
- In every other case, including a connector result, a listing that differs from the build, or a file shown without a SHA-256, `status` does the full read it does today.
- `publish`, the read that confirms a publish, `pull` and `restore` keep the full read.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `claude-adapter`: a `status` with a record and the build may answer from the built-in files listing alone.

## Impact

- `crates/sitesync-claude`: `status`, the build reader and the built-in title check.
- `docs/adapters.md`: how `status` reads a built-in copy.
- A connector `status` with a record and the build costs one more round.
