# Proposal

## Why

A hosted copy of a sitesync site carries no version, changelog or source commit that a reader or maintainer can see, so nobody can tell from the page which merge it runs. This change is the second slice of issue #203, after the reconciler of `reconcile-merges-with-deployed-copies`: it stamps each build with where it came from, without making a merge that leaves the site alone publish anything.

## What Changes

- A new command, `sitesync stamp SITE --out BUILD`, writes `BUILD/sitesync-build.json` and `BUILD/sitesync-changelog.json` from local git history. It asks `git` only for commits and their own times: it opens no network connection and never reads the clock.
- `sitesync-build.json` holds `source_commit` (the last commit that changed the build's inputs, never a record commit), `source_date_epoch` (that commit's time), `version` (`git describe` of that commit), `label`, the site's name, and links to the pull request and issue when the commit names them and a GitHub repository is given. It never holds a digest of the build it sits in.
- `sitesync-changelog.json` lists the Conventional Commit titles of the commits that changed the same inputs, newest first. No release tool is added.
- Every value the command writes comes from git history, which a contributor controls, so it refuses a label or tag that could carry markup, an input path outside the checkout, a shallow clone, uncommitted changes to the inputs and a build that already holds a stamp.
- `mise run site:build --stamp PROGRAM` stamps each demo build and puts `sitesync-label` and `sitesync-commit` meta tags in each page. The Pages workflow fetches full history and passes `--stamp`.
- `site/shared/sitesync.js` reads those tags and shows the label and short commit at the foot of the page. It fetches nothing to do so.
- `docs/reconcile.md` and `docs/static-sites.md` explain the stamp.

Out of scope: the "new version available" banner, which waits for a live check that a page on a Claude artifact and on a ChatGPT Site can fetch a file from its own build; tagged site releases; crate releases (#11).

## Capabilities

### New Capabilities

- `build-stamp`: the files that say which commit, version and changes a build holds, how they are derived from git, and how a page shows them.

### Modified Capabilities

None. `plan` and `apply` compare digests as before; the stamp is part of the build they digest.

## Impact

- New: `crates/sitesync-sdk/src/stamp.rs`, `crates/sitesync/src/stamp_cmd.rs`, `crates/sitesync/tests/stamp.rs`.
- Changed: `crates/sitesync-sdk/src/git.rs` (history questions), `crates/sitesync/src/main.rs` (the command), `crates/sitesync/tests/reconcile_example.rs` (an unrelated merge publishes nothing), `.mise/tasks/site/build` and `build-test`, `.github/workflows/pages.yml` (full history, `--stamp`), `site/shared/sitesync.js`, `site/shared/site.css`, `tests/js/sitesync.test.mjs`, docs.
- No new crate. No change to exit 4 handling.
