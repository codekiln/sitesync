# Tasks

## 1. Page title

- [x] 1.1 Add a bounded page-title reader to `crates/sitesync-claude` with a unit test for each refusal (missing, oversized, control character, markup, unknown reference) and for decoding; verify with `cargo test -p sitesync-claude`.
- [x] 1.2 Refuse a publish whose page title differs from the configured title before any call, with an end-to-end test that the host gets no call; give the existing end-to-end builds the configured title; verify with `cargo test -p sitesync-claude`.

## 2. Docs and checks

- [x] 2.1 Update the Claude section of `docs/adapters.md`; verify with `rumdl check docs/adapters.md`.
- [x] 2.2 Run `mise run ci` and see it pass.

## Workflow follow-up

- Archive the change before the pull request.
