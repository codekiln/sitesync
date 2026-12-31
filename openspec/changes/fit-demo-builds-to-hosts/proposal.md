# Proposal

## Why

Every demo except the canal-lock piece fails `sitesync check --adapters` on its Claude copy ([#259](https://github.com/codekiln/sitesync/issues/259)), so `sitesync plan` would refuse to publish it. Each demo links to the home page with `../`, which climbs out of an artifact, and ships `data/*.jsonl` and `ai/*.md`, types the artifact host does not serve. CI never built those copies, so nothing caught it.

## What Changes

- `site:build` writes the home link `../` per copy: Pages keeps it; Claude and ChatGPT copies get the Pages home of the repository in the page's `sitesync-forms` tag.
- `site:build --copy claude` keeps each rows file and each `ai` feature's instructions under its name plus `.txt`, and tags every page `<meta name="sitesync-text-suffix" content=".txt">`.
- `site/shared/sitesync.js` adds `.txt` to the rows and instructions files it fetches when the page carries that tag with that exact value.
- A new `mise run site:fit`, part of `mise run ci`, builds every demo's copies and runs `sitesync check --adapters` with the local adapter programs and no host.
- `SERVED_TYPES` is unchanged.

## Capabilities

### New Capabilities

### Modified Capabilities

- `demo-deploy`: every demo's copies fit their hosts, and CI checks it.

## Impact

`.mise/tasks/site/build`, `.mise/tasks/site/fit`, `.mise/tasks/ci`, `site/shared/sitesync.js`, `site:build-test`, `tests/js/sitesync.test.mjs` and `docs/static-sites.md`. No change to the SDK, the CLI, any adapter or row merging.
