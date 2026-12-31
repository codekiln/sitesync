# Proposal

## Why

A stamped build already carries its version, commit and changelog, but a reader can see only the version line, and only on pages that open a site with `site/shared/sitesync.js`. The changelog sits in `sitesync-changelog.json`, which nothing links to, and `demo:deploy` builds the Claude and ChatGPT demo copies without a stamp, so those copies show no version at all ([#203](https://github.com/codekiln/sitesync/issues/203)).

## What Changes

- `sitesync stamp` also writes `sitesync-changelog.html`: a static page listing the same entries as `sitesync-changelog.json`, with every value escaped, no script and no request to any other address. The two JSON files are unchanged.
- `site:build --stamp` gives each stamped page a `sitesync-changelog` tag holding the page's relative path to that page, so the link resolves from a page in a nested folder too.
- The build line adds a "Changes" link to the changelog page when the tag is present and well formed.
- The browser module exports `showBuild`, so a page that opens no site, such as the piece demo and the home page, shows the same line.
- `demo:deploy` passes `--stamp sitesync` to `site:build`, so every demo copy it builds carries its version and changelog.
- `site:build-test` fails when a stamped page lacks its tags, its changelog link, or the file the link names.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `build-stamp`: the stamp writes a changelog page and refuses a build that already holds one; the build line links to it and shows on pages that open no site; CI checks the stamped copies.
- `demo-deploy`: the deploy builds each copy with a stamp.

## Impact

- `crates/sitesync-sdk/src/stamp.rs`, `crates/sitesync/tests/stamp.rs`: the new page and its tests. Standard library only.
- `site/shared/sitesync.js`, `tests/js/sitesync.test.mjs`, `site/piece/piece.js`, `site/index.html`.
- `.mise/tasks/site/build`, `.mise/tasks/site/build-test`.
- `crates/sitesync-live/src/deploy.rs`, `crates/sitesync-live/tests/deploy.rs`.
- `docs/static-sites.md`, `docs/reconcile.md`.
- Whether a Claude artifact and a ChatGPT Site serve the extra page stays untested; no live run is part of this change.
