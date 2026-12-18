# Proposal

## Why

A static site generator's build, such as a Quartz garden, publishes to GitHub Pages and a ChatGPT Site as it is, but on a Claude artifact most of its pages cannot be opened and a whole garden does not fit. Today sitesync publishes such a build without warning and the failure shows only when a reader clicks a link, or when the Artifact tool refuses a file type or a file count in the middle of `apply`. Issue [#123](https://github.com/codekiln/sitesync/issues/123) measured the limits; a test publish of one section of a garden on 2026-12-17 found the fixes and where each belongs.

## What Changes

- An adapter's `describe` may report what its host can serve: the most files and bytes in one copy and in one file, the file types it serves, and whether it serves a path only by its exact file name (`"paths": "exact"`) or also finds `x.html` and `x/index.html` for `x` (`"paths": "pretty"`).
- `plan` and `check --adapters` refuse a copy whose build breaks what its adapter reports: too many files, a file too large, a file type the host does not serve, or, on an exact-path host, an internal link or source in an HTML file that names no file in the build. Each refusal names the files or links.
- The Claude adapter's `describe` reports the built-in Artifact tool's limits (511 files and 256 MB in a version, 23 MB per file, the served types) and `"paths": "exact"`. A build of 256 to 511 files publishes in more than one call to the same artifact, at most 255 files each, in place of today's refusal above 256 files.
- The ChatGPT and Pages adapters need no change: a `describe` answer without `paths` reads as `"pretty"`, which is how both hosts serve paths. Reporting their size limits can follow in a later change.
- A new guide, `docs/static-sites.md`, describes how a static site generator's build becomes one build per copy: the site's own build rewrites links for an exact-path host, leaves out generated preview images, and splits a large site into sections, one Claude artifact each, whose links to other sections point at the Pages copy. sitesync checks the result; it does not rewrite a build.

## Capabilities

### New Capabilities

- `build-fit`: the checks `plan` and `check --adapters` make that a copy's build fits what its host can serve, including links on an exact-path host.

### Modified Capabilities

- `adapter-protocol`: `describe` may report file and byte limits, served file types and path handling.
- `claude-adapter`: reports the built-in tool's limits and exact paths, and publishes a build of up to 511 files in calls of at most 255.

## Impact

- `crates/sitesync-sdk`: `protocol` reads the new `describe` fields; `publish` and `sync` run the new checks before any status request.
- `crates/sitesync-claude`: `describe`, the file limits in `artifact.rs`, and a publish split into several calls.
- Documentation: `docs/adapters.md`, `docs/architecture.md` and the new `docs/static-sites.md`.
- No new crate. The link check reads HTML with the standard library: it looks only at `href` and `src` attributes.
