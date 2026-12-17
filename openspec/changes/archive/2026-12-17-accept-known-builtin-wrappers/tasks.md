# Tasks

## 1. Known skeletons

- [x] 1.1 Replace `WRAP_HEAD` and `WRAP_TAIL` in `crates/sitesync-claude/src/host.rs` with `WRAPPERS`, the 2026-12-17 skeleton first and the #83 skeleton after it, and compute one host form per skeleton in `read_build`; a unit test holds the 2026-12-17 head
- [x] 1.2 Accept any known host form in `files_digest_as_build`, `listing_shows_build` and `confirm`, and name `WRAPPERS` in the failure message; `cargo test -p sitesync-claude` passes
- [x] 1.3 End-to-end tests: a publish stored in the newest skeleton records the copy and plans nothing after; a copy stored in the older skeleton plans nothing through the listing and through the full read; an unknown skeleton still fails the confirming read and writes no record

## 2. Documentation

- [x] 2.1 Describe the list of known skeletons in `docs/adapters.md`, and run `mise run ci`

## Workflow follow-up

- Sync the delta spec and archive the change in a second pull request.
