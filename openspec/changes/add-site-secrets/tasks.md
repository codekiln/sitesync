# Tasks

## 1. Parse secrets in the manifest

- [x] 1.1 Add `Secret`, its `Answer` (`Use`, `NotNeeded`, `Unsupported { reason }`) and `Manifest.secrets` to `crates/sitesync-sdk/src/manifest.rs`, parse `secrets` with the name rule, the required `purpose`, every-copy `on`, the three answers and the unused-secret refusal, and verify with `cargo test -p sitesync-sdk --test secrets`.
- [x] 1.2 Refuse value-holding keys and value-looking names, purposes and reasons without repeating the text, and verify with tests named for each refusal in `crates/sitesync-sdk/tests/secrets.rs`.
- [x] 1.3 Add a feature's optional `secrets` list, refuse an undeclared or repeated name, and refuse a feature used on a copy where a listed secret is `unsupported`; verify with tests in `crates/sitesync-sdk/tests/secrets.rs` and that `cargo test -p sitesync-sdk --test features` still passes.

## 2. Show secrets in check

- [x] 2.1 Add a summary per secret to the check report in `crates/sitesync-sdk/src/site.rs` and print `NAME (secret): …`, indented two spaces, in `crates/sitesync/src/main.rs`; verify with a CLI test on a made-up site that checks the line and that the purpose is not printed.

## 3. Document

- [x] 3.1 Document `secrets` and a feature's `secrets` in `docs/manifest.md`, and point to it from `docs/abilities.md` ("The key") and `docs/security.md`; verify the example in the guide passes `sitesync check` in a test.

## 4. Integration

- [x] 4.1 Run `mise run ci` and `openspec validate add-site-secrets --strict`, and verify both pass.

## Workflow follow-up

- Archive the change in a follow-up pull request after this one merges.
