# Tasks

## 1. The author-name rule

- [x] 1.1 Add the author-name rule to `crates/sitesync-sdk/src/text.rs` with unit tests in `crates/sitesync-sdk/tests/json_and_patterns.rs` for 100 and 101 code points (multi-byte), trimming, whitespace only, each refused character class, an email, and markup kept; verify with `cargo test -p sitesync-sdk`.
- [x] 1.2 Use the rule for `author_name` in `merge::clean`, so a bad name is dropped and its row kept; add tests in `crates/sitesync/tests/hostile.rs` for an oversized name, a name with a tab, escape, U+202E or U+2028, a name with markup, and a name with an email, each running `check` on the written file, and a test that `check` reports a hand-edited `data/` row with a 101-character name; verify with `cargo test -p sitesync --test hostile`.
- [x] 1.3 Say in `docs/rows.md` what an author name may hold, that it is published and never an identity, and that a pull adds no name to a row git holds; verify with `rumdl check docs/rows.md`.

## 2. The adapters

- [x] 2.1 In `crates/sitesync-claude/src/rows.rs`, remove `author_name`, `author_id` and `author` from a row before its fields are checked, and answer a name that meets the rule as `author.name`; add unit tests for a name, a missing, null or empty one, a non-text one (number, list, object), an oversized one, one with a control character, markup kept as text, and a row claiming another reader's name and id; verify with `cargo test -p sitesync-claude`.
- [x] 2.2 In `crates/sitesync-chatgpt/src/rows.rs`, use the rule for `member_name`, with a test for a 101-character name; verify with `cargo test -p sitesync-chatgpt`.
- [x] 2.3 Update the Claude row description and pull paragraph and the ChatGPT pull paragraph of `docs/adapters.md`; verify with `rumdl check docs/adapters.md`.

## 3. Checks

- [x] 3.1 Run `mise run ci` and see it pass.

## Workflow follow-up

- Archive the change before the pull request.
