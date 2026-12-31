# Proposal

## Why

No demo page saves a reader's row on a Claude artifact: `site/chat/chat.js` keeps new messages in memory until the page reloads, so a submission written on the Claude copy can never reach git ([#270](https://github.com/codekiln/sitesync/issues/270)). `pull --from claude` already reads one document per reader, `readers/<reader id>`, but nothing writes that document the way `docs/adapters.md` describes.

The artifact's database gives a page only a whole-document write that is last-writer-wins. Neither the repository nor the runtime's type definitions show a conditional write or an atomic append a page can use, so two devices of one reader that save at the same time can lose a row, as [#218](https://github.com/codekiln/sitesync/issues/218) showed on a synthetic stand-in. A writer that published copies turn on would lose rows silently.

## What Changes

- The browser module, `site/shared/sitesync.js`, gains a writer for the reader's own document on a Claude artifact. It reads `readers/<own id>`, merges the reader's row into the collection's list by row id, keeps every other key, and writes the document back. A retry with the same row id adds nothing.
- The writer is off on every published copy. Only an environment a test builds can turn it on; the module the pages import never does, and no tag, manifest key or reader setting reaches it.
- The writer refuses, writing nothing, a read the store has not confirmed, a document it cannot read safely, and a row id it does not accept. It reports a write the store rejects.
- The chat demo asks for the writer and, as on every published copy it gets none, keeps today's in-memory messages.
- A sequential round trip in the tests carries what the writer stored through `sitesync pull` with fake ids: the row arrives once, from the Claude copy, and a second pull changes nothing. It does not show that concurrent appends are safe.
- `docs/adapters.md`, `docs/offline.md`, `docs/make-your-own-copy.md` and `README.md` say what the writer does, why it is off, and what was and was not verified.

## Capabilities

### New Capabilities

- `claude-row-writer`: how the browser module saves a reader's own row in a Claude artifact's database, when it may, and what it refuses.

### Modified Capabilities

None. The document layout `pull` reads, in `claude-adapter`, does not change.

## Impact

- `site/shared/sitesync.js`, `site/chat/chat.js`.
- `tests/js/stand-ins.mjs` (a database and user stand-in modeled on the runtime's type definitions), `tests/js/claude-row-writer.test.mjs`, `crates/sitesync-claude/tests/e2e.rs` and one fixture holding the stored document.
- No change to the SDK, the CLI, row merging or any adapter program. No package.
- [#52](https://github.com/codekiln/sitesync/issues/52), the live check of a private reader submission from publish to git, stays open, as does the concurrent-append case from #218.
