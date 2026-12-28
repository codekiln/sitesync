# Offline use

sitesync does not yet make a page work offline. This guide says what each host allows today, what is still unknown, and the contract sitesync plans for pages that keep working without a network. The plan and its sources are in the [offline sync design](../openspec/changes/add-offline-sync-contract/design.md), and the requirements in the [offline-sync spec](../openspec/changes/add-offline-sync-contract/specs/offline-sync/spec.md).

## What each host allows

| | GitHub Pages | ChatGPT Site | Claude artifact |
| --- | --- | --- | --- |
| Open the app with no network | Yes, by the service worker specification; not yet tried on a live Pages site. | Unknown. | Unknown, and unlikely: the artifact runs inside claude.ai, so it cannot be installed as an app. |
| Queue a reader's writes offline | Only as an issue form to open later, because Pages stores no rows. | Yes, once the Site's own server code keeps the write contract below. | Partly: a repeated write is harmless, but two devices of one reader can overwrite each other's changed rows. |
| Install as an app | Yes. | Unknown. | No. |

"Unknown" means no public document or test in this repository settles it. The design lists the check that would settle each one.

A self-hosted Cloudflare deployment, where the owner controls the server code and response headers, can meet every part of the contract. sitesync has no adapter for it yet.

## How an offline page will work

1. **The app opens from a cache.** A service worker keeps every file of one build. A new build replaces the cache only after all of its files are stored, so a page never mixes two builds.
2. **Writes wait in an outbox.** Each write gets an id when the reader makes it. The outbox survives a reload, and the page sends its writes in order when the network returns. With several tabs open, only one sends.
3. **The host stores each write once.** A write that arrives twice, because an answer was lost, is stored once. This is why the id is chosen in the browser and never changes.
4. **The page catches up after a cursor.** It asks the host for rows changed since the last position it read. Positions come from the host, never from the reader's clock.
5. **A conflict is shown, not lost.** When a reader changes a row, such as a channel's topic, that someone else changed in the meantime, the host refuses the change and the page shows both versions so the reader can choose.
6. **Rows reach git as before.** `sitesync pull` reads an offline write only after its host stored it, and merges it like any other row. A write still in a reader's outbox is not in git yet.

## Things a site owner should know

- **Safari can delete a site's local data** after 7 days without a visit, unless the reader added the app to the home screen. Unsent writes are deleted with it, so tell readers to add the app to the home screen if they rely on offline use.
- **Sites under one Pages address share browser storage.** An offline page names its storage after its site, so signing out of one site leaves the others alone.
- **Signing out deletes the account's local data**, after the page offers to send unsent writes or save them to a file. A saved file is for the reader; sitesync never imports it into git, because the file cannot prove who wrote it.
- **A device that stays offline keeps its copy readable** to anyone who holds it until the page goes online again. Keep sensitive collections out of the offline store if readers share devices.
- **Background Sync works only in Chromium browsers.** A page sends its outbox when it opens, when the network returns and when the tab comes back into view, so it does not depend on Background Sync.

## When to use a CRDT instead

A conflict-free replicated data type (CRDT), such as Automerge or Yjs, merges edits that several people make to the same document at the same time, even offline. Messages, comments and ratings do not need one: each row has one author. Consider a CRDT only for something like a shared note that several readers edit together, and keep it out of the collections sitesync brings into git, because sitesync cannot check what a CRDT stores. The design's section "When a CRDT is worth it" gives the full conditions.
