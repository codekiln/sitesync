# Tasks

## 1. Changelog page from the stamp

- [x] 1.1 Render `sitesync-changelog.html` in `crates/sitesync-sdk/src/stamp.rs` with one escape function, the strict policy, and links only to the repository's commits and pull requests; verify unit tests cover escaping and the link rules
- [x] 1.2 Refuse a build that already holds `sitesync-changelog.html`, writing nothing; verify a test named for the planted page in `crates/sitesync/tests/stamp.rs`
- [x] 1.3 Add CLI tests for a hostile title, determinism (two folders, same bytes), no links without `--repository`, and unchanged JSON files; verify `cargo test -p sitesync --test stamp`

## 2. Build line link on every page

- [x] 2.1 Export `showBuild` from `site/shared/sitesync.js`, add the "Changes" link for a well-formed `sitesync-changelog` tag, and have `openSite` call it; verify `mise run js:test` with tests for a hostile tag, a page that opens no site and a single line
- [x] 2.2 Call `showBuild` from `site/piece/piece.js` and from a module script in `site/index.html`; verify in the stamped local builds that both pages show the line
- [x] 2.3 Write the `sitesync-changelog` tag per page depth in `.mise/tasks/site/build`; verify a nested page gets `../sitesync-changelog.html`

## 3. Stamp the deployed demo copies

- [x] 3.1 Pass `--stamp sitesync` in `crates/sitesync-live/src/deploy.rs`; verify `cargo test -p sitesync-live --test deploy` checks the stand-in `mise` received it

## 4. CI and docs

- [x] 4.1 Extend `.mise/tasks/site/build-test` to stamp every demo's three copies and the home page in a scratch repository and check each page's tags and changelog file; verify `mise run site:build-test`
- [x] 4.2 Update `docs/static-sites.md` and `docs/reconcile.md` for the changelog page and link, and say that live host reachability is untested; verify `mise run docs:lint`
- [x] 4.3 Run `openspec validate show-build-changelog --strict` and `mise run ci`

## Workflow follow-up

- Sync the delta specs and archive the change after the pull request merges.
