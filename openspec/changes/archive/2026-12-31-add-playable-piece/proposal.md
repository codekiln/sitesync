# Proposal

## Why

A small interactive piece, such as a gate that opens, often needs several script modules, an image and a sound. Every demo today ships one script and text files, and CI opens no demo's Claude or ChatGPT build, so nothing shows that a build with several modules and binary files arrives whole and working on every copy that `site:build` writes ([#257](https://github.com/codekiln/sitesync/issues/257)).

## What Changes

- Add a demo, `site/piece`: a short note beside an original playable piece, a canal lock a reader works to bring a boat upstream. The piece loads three script modules, a stylesheet, a PNG image and two WAV sounds, all made for this repository.
- Add a generator that writes the piece's PNG and WAV files from code, with no package, and a check that the committed files match what it writes.
- Add a CI task, `browser:piece`, that builds the demo's Pages, Claude and ChatGPT copies, checks each build against the limits its adapter's `describe` reports, serves each build the way its host serves it, and plays the piece in headless Chrome from each.
- List the demo on the home page and in the docs, and say in `docs/static-sites.md` which of the piece's file types each host serves, with the source in the repository.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `demo-deploy`: adds a requirement that a demo's playable piece carries every file it loads into each copy's build and runs from each build, checked in CI.

## Impact

- New files under `site/piece/`, `.mise/lib/`, `.mise/tasks/` and `tests/browser/`; `mise run ci` gains `browser:piece` and its assets check.
- No change to the SDK, the CLI or any adapter; no new package.
- The Pages workflow publishes the new demo the way it publishes the others, since it builds every `site/*/sitesync.json`.
