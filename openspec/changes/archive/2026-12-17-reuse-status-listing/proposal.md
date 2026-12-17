# Proposal

## Why

The listing-only `status` from the `light-builtin-status` change asks for `list_artifact_files` first. When that listing does not show the build, the full read starts over and asks for the listing again, so a plan that finds a changed build costs three rounds where it used to cost two, and a connector copy with a record pays the same extra round ([#82](https://github.com/codekiln/sitesync/issues/82), problem 2). Each round is one more agent turn.

## What Changes

- When the listing-only `status` gets a listing that does not show the build, the full read reuses that listing and asks for the rest in one round: the page with `read_artifact_files` for the built-in tools, or `read_artifact` with `read_artifact_declaration` for the connector.
- The full read keeps every check it makes today, including that every version it reads equals the listing's.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `claude-adapter`: the full read that follows a listing-only `status` reuses that listing.

## Impact

- `crates/sitesync-claude`: `status` and the full read.
- `docs/adapters.md`: how `status` reads a copy whose listing does not show the build.
