## Why

The merge is where a mistake loses or leaks reader data, so the first slice of sitesync is a checker and a merge that run on files, with no network. They are useful before any host adapter exists: another program saves a host's rows to a file, and sitesync decides what reaches git.

## What Changes

- The SDK parses a site's manifest into types where a link without a reason, a link to a copy where readers cannot write, a form on a `state` collection, or a field named like a key the merge stamps cannot be represented.
- `sitesync check [SITE]` reports every row or file that breaks the manifest.
- `sitesync pull [SITE] --from HOST ROWS_FILE` merges one host's rows of one collection into `data/<collection>.jsonl`.

## Capabilities

### New Capabilities

- `site-check`: what `check` accepts and refuses.
- `row-merge`: how `pull` merges a host's rows into git and what it refuses.

### Modified Capabilities

None.

## Impact

New SDK modules `manifest`, `merge` and `site`; new CLI commands `check` and `pull`. No new dependencies.
