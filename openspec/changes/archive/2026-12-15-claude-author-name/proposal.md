# Proposal

## Why

The Claude adapter gives each pulled row `author_id`, the reader's document id, and no `author_name`. A site that shows who wrote a row shows every row pulled from a Claude artifact as anonymous on the other copies (issue #65). A page on the artifact can store the name its reader chose inside the row it writes, but the adapter does not read it.

The core keeps `author_name` from any host with no length limit, and refuses a whole row when the name holds a control character. The ChatGPT adapter, for the name Sites records for a member, uses a different rule: at most 200 bytes, and a bad name is dropped while the row is kept.

## What Changes

- The Claude adapter reads a row's top-level `author_name` and answers it as the row's `author.name`. A missing, null, empty or non-text name gives no name; the row is kept and the read's completeness does not change.
- The adapter removes `author_name`, `author_id` and `author` from a row before it checks the row's fields, so an author claim of any type neither becomes a field nor gets the row skipped. The author id stays the reader's document id.
- `author_name` stays a reserved key, never a declared field, and is kept for every collection.
- One rule for an author name, for every host and every rows file: after trimming, at most 100 characters (Unicode code points), and no control character, bidirectional formatting character, line or paragraph separator, or invisible zero-width character, and no email address. A name that breaks the rule is dropped and its row is kept. **BREAKING** for a rows file in git that holds such a name: `check` reports the row until the name is removed. Today a name with a control character refuses the row; it now drops the name.
- The ChatGPT adapter uses the same rule for `member_name`, in place of its 200-byte check.
- `docs/adapters.md` and `docs/rows.md` say what a name may hold, that it is never an identity, that it is published in git, and that a pull does not add a name to a row git already holds.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `claude-adapter`: pulled rows carry the reader-written `author_name` as the author's name, and author keys in a row never affect the row's author id or whether the row is read.
- `chatgpt-adapter`: a member's name follows the shared author-name rule.
- `row-merge`: an author name that breaks the rule is dropped, not the row.

## Impact

`crates/sitesync-sdk/src/text.rs` (the shared rule), `crates/sitesync-sdk/src/merge.rs`, `crates/sitesync-claude/src/rows.rs`, `crates/sitesync-chatgpt/src/rows.rs`, their tests and `crates/sitesync/tests/hostile.rs`; `docs/adapters.md`, `docs/rows.md`. No change to the protocol or the manifest. Every name in the demo site's `data/` is under 32 characters and plain, so `check` keeps passing there.
