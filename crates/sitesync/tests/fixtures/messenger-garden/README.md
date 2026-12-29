# Messenger knowledge-garden fixture

Made-up data for `crates/sitesync/tests/messenger_garden.rs`, a rehearsal of an app repository and a data repository kept apart. It holds no real person, account or conversation.

- `site/sitesync.json` is the app repository's manifest. It declares three collections: `pages` (a namespace tree of garden pages, published), and `threads` and `messages` (discussion about a page, private because they do not say `publish`).
- `data-root/` is the data repository's data root. A page's id (`claude:pg-…`) stays the same when its `namespace` changes, so a rename moves a page without breaking the threads that name its `host_id`. A thread names its page in `page`, and a message names its thread in `thread` and, for a reply, its parent message in `parent`.
- Every value that must never reach an export, the app repository or a command's output holds `PRIVATE-SENTINEL`. Message `claude:m-3` is removed with a tombstone, so no Markdown names it.
