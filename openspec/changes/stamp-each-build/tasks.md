# Tasks

## 1. The stamp in the core

- [x] 1.1 Add history questions to `git.rs` (shallow, last commit for pathspecs, message, describe, log entries) and `stamp.rs` with field derivation, label and changelog parsing and every refusal; verify with unit tests in `stamp.rs`
- [x] 1.2 Add `sitesync stamp` in `crates/sitesync/src/stamp_cmd.rs`, with help text; verify `crates/sitesync/tests/stamp.rs` covers each field, a record commit, the links, the changelog filter and a test named for each refusal

## 2. An unrelated merge publishes nothing

- [x] 2.1 Stamp the build in `reconcile_example.rs` and add a case where a merge outside the site leaves the digest unchanged and the run publishes nothing and calls `gh` no time, while a merge inside the site publishes; verify `cargo test -p sitesync --test reconcile_example`

## 3. The demo builds and the browser module

- [x] 3.1 Add `--stamp PROGRAM` to `site:build`, with the label and commit meta tags, and a check in `site:build-test`; verify `mise run site:build-test`
- [x] 3.2 Give the Pages workflow `fetch-depth: 0` and `--stamp target/release/sitesync`; verify by reading the workflow
- [x] 3.3 Read the tags in `site/shared/sitesync.js`, show the build line, style it in `site.css`, and test stamped, unstamped and hostile tags in `tests/js/sitesync.test.mjs`; verify `mise run js:test`

## 4. Documentation

- [x] 4.1 Describe the stamp in `docs/static-sites.md` and `docs/reconcile.md`, and the module in `docs/architecture.md`; verify `mise run docs:lint`
- [x] 4.2 Run `mise run ci` and verify it passes

## Workflow follow-up

- Archive the change after it merges and the build-stamp spec is synced.
- The banner waits for the live fetch check in #203.
