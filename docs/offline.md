# Offline use

sitesync is building offline support in steps. Today a page can open with no network, keep a reader's writes and attached files until the network returns, and sign a reader out without losing them. This guide says what each host allows, what is still unknown, how to make a page open offline, and the contract sitesync follows for pages that keep working without a network. The plan and its sources are in the [offline sync design](../openspec/changes/archive/2026-12-29-add-offline-sync-contract/design.md), and the requirements in the [offline-sync spec](../openspec/specs/offline-sync/spec.md).

## What each host allows

| | GitHub Pages | ChatGPT Site | Claude artifact |
| --- | --- | --- | --- |
| Open the app with no network | Yes, by the service worker specification, and the app shell passes the local test; not yet tried on a live Pages site. | Unknown. | Unknown, and unlikely: the artifact runs inside claude.ai, so it cannot be installed as an app. |
| Queue a reader's writes offline | Only as an issue form to open later, because Pages stores no rows. | Yes, once the Site's own server code keeps the write contract below. [The offline write and read routes](adapters.md#the-offline-write-and-read-routes) describes that code and a sample, checked only on this machine. The browser module's writer for a Site is off on published copies until a live Site shows how it identifies a reader ([How a page saves a row on a ChatGPT Site](adapters.md#how-a-page-saves-a-row-on-a-chatgpt-site)). | Partly: a repeated write is harmless, but two devices of one reader can overwrite each other's rows, both changed rows and new `append` rows. See [Offline on a Claude artifact](#offline-on-a-claude-artifact). |
| Install as an app | Yes. | Unknown. | No. |

"Unknown" means no public document or test in this repository settles it. The design lists the check that would settle each one.

A self-hosted Cloudflare deployment, where the owner controls the server code and response headers, can meet every part of the contract. sitesync has no adapter for it yet.

## Offline on a Claude artifact

A Claude artifact can keep only part of the offline contract. Of the 17 cases in the conformance fixture in `tests/browser/`, the repository's code shows one holds on an artifact, ten depend on facts no one has checked on a live artifact, five cannot pass on an artifact today, and one holds only in part. No case has run against an artifact. Every case runs against the local stand-in host or the sample ChatGPT Site route, and one also runs against a synthetic stand-in for the whole-document save described below, which models that documented save and nothing else about an artifact. So the table below rests on the adapter's code, its spec, the design and that stand-in, not on a run against a real artifact.

Three facts decide most cases:

- **Whether the artifact's frame has storage is unverified.** An artifact runs in a frame on claude.ai, from a sandboxed origin. A frame sandboxed without `allow-same-origin` gets no IndexedDB, Cache Storage, service worker or Web Locks; the design's [local probe](../openspec/changes/archive/2026-12-29-add-offline-sync-contract/design.md#a-local-probe) showed this in headless Chrome. Which sandbox flags an artifact's frame has is not known, so every case that keeps writes in the browser depends on it.
- **The database offers no conditional write or change sequence that sitesync knows of.** The page saves a row by reading the reader's document, changing it and writing it back ([Where readers' rows live](adapters.md#where-readers-rows-live)). A recorded listing shows a `version` per document (`crates/sitesync-claude/tests/fixtures/builtin-db-list.txt`), but whether a write can be made conditional on that version, or rows read after a position the host gives, is unverified. The artifact runtime's type definitions describe a page's write as replacing the whole document, last writer wins, with no transactions, and give a page's read no version; that is what the definitions say, not something a live run has shown.
- **The page writes to the database itself.** The browser module gives `site.openLocal()` no `send` for an artifact's database (`site/shared/sitesync.js`), so a page on an artifact supplies its own, and nothing in this repository tests one.

| Fixture case | On a Claude artifact | Source |
| --- | --- | --- |
| A write that never reached the host | Holds. `pull --from claude` reads only rows stored in the artifact's `readers` documents, so a write still in a browser's outbox cannot reach git. | `crates/sitesync-claude/src/rows.rs`; the `claude-adapter` spec, "Rows come from one document per reader" |
| A message written offline | Unverified: needs IndexedDB in the artifact's frame. | Design, "What each host allows", "Can a service worker register?" |
| A retry keeps the id | Unverified: needs IndexedDB in the artifact's frame. | Same |
| Reload while offline | Unverified: needs IndexedDB in the artifact's frame. | Same |
| Two tabs reconnect together | Unverified: needs IndexedDB and Web Locks in the artifact's frame. If several tabs do send, a repeated row id is harmless, as the next row says. | Design, D4 |
| Duplicate delivery | Unverified on a live artifact. A page that replaces a row with the same id in the reader's document stores each write once. A page that adds a second row with that id costs the pull: the adapter keeps the first and skips the second, which makes the read incomplete. | `rows.rs` test `a_repeated_row_id_in_one_document_keeps_the_first`; design, D5 |
| A lost answer | Unverified on a live artifact. The browser module's writer, off on published copies, re-reads the reader's document before each write and does not add a row whose id is already there, so a retry with the same id stores the row once; its tests run against a stand-in only ([How a page saves a row](adapters.md#how-a-page-saves-a-row)). Finding its own write shows only that this device's write is there at that moment, not that it stays there when another device writes; see the next row. | Design, D5 |
| Two devices append to one reader document | Partial until an atomic append or a conditional write is checked on a live artifact. On the synthetic whole-document stand-in, both devices read the same empty document, each writes and reads back its own message, and the host keeps only the second. Nothing has been observed on a real artifact for this case: whether its database can append a row by itself, or refuse a write made from an older `version`, is unverified. This corrects the design's D5, which says re-reading makes `append` rows converge. For this reason the browser module's writer is off on published copies. | `tests/browser/document.mjs` and `expected-failures.json`; `sitesync-fake-sync-host --writes document`; [Where readers' rows live](adapters.md#where-readers-rows-live); `crates/sitesync-claude/tests/fixtures/builtin-db-list.txt` |
| Sign-out with unsent writes | Unverified: needs IndexedDB in the artifact's frame. The account is the reader's claude.ai account, and how a page learns that a reader signed out of claude.ai is not known. | Design, D8 |
| Another account signs in | Unverified, for the same reasons. | Design, D8 |
| Two sites on one origin | Unverified: whether two artifacts share an origin is not known. The browser module names each database and cache after its site, so two sites stay apart either way, if the frame has storage. | Design, "What each host allows", "Is storage kept?" |
| A photo sent offline | Unverified, and at risk. The case needs the host to store a photo once even when an upload's answer is lost and the page sends it again. The browser module's upload handle on an artifact gives the artifact's `assets` capability only the file, not its SHA-256, and whether the artifact stores the same file twice is not known. It also needs IndexedDB in the artifact's frame. `pull` reads uploads only through the claude-artifacts connector. | `claudeHandle` in `site/shared/sitesync.js`; [Uploads from a Claude artifact](adapters.md#uploads-from-a-claude-artifact) |
| Catching up after a flight | Cannot pass. The case needs a cursor taken from the host's own sequence, and the artifact's database offers none that sitesync knows of. D6 plans a list of the documents read and a hash of each instead; it is not built. | Design, D6 |
| The store was replaced | Cannot pass, for the same reason: the cursor must name the store, and nothing does yet. | Design, D6 |
| Two devices change one setting | Cannot pass. Two devices of one reader write the same document, and with no conditional write the later write replaces the earlier one. | Design, D5 and "Risks / Trade-offs" |
| Conflict recovery | Cannot pass. The artifact never refuses a write, so the page has no conflict to show. | Design, D7 |
| Opening the app offline after an update | Cannot pass. A reader opens claude.ai, not the artifact, so the artifact cannot be installed, and opening it offline depends on claude.ai's own page. Whether a service worker can register in the frame at all is unverified. | Design, "What each host allows", "Can the app be installed?" |

The live checks that would settle each "Unverified" are listed in the design's "What each host allows" table. One more is open for two devices appending: whether a write to an artifact's database can add one row by itself, or be made conditional on the document's `version`, so a write from an older read is refused. All of these checks run outside this repository.

## Make a page open offline

A page opens offline when a service worker keeps its build. To opt in, put three files in the build's root folder, beside `index.html`:

- `sitesync-sw.js`, holding the one line `importScripts("shared/sitesync-sw.js");`. It must be in the site's own folder, because a service worker only controls pages in its own folder and below.
- `sitesync-shell.json`, listing every file the page needs to open, relative to that folder: `{"files": ["index.html", "app.js", "shared/sitesync.js", "sitesync.json", "data/messages.jsonl"]}`. A file missing from the list fails offline; a listed file the host lacks stops the build from being kept at all.
- `sitesync-build.json`, the stamp `sitesync stamp` writes (see [Static site builds](static-sites.md)). Its `version` names the build.

Then call `site.openShell()` after `openSite()`. It resolves to `{ ok: true }` once the browser holds the build, or to `{ ok: false, reason }` when it cannot, such as on a page with no stamp or a host that allows no service worker; the page still works online. A page that does not call it gets no service worker.

The service worker serves the page from its cache first, then checks for a newer build in the background. A newer build is used from the next time the page opens, and only after all of its files are stored. The design's "The app shell" section has the details.

## Sign a reader out

A page that keeps writes with `site.openLocal()` signs a reader out with the local store's `signOut()`. Writes the host has not confirmed are only in this browser, so the page asks the reader what to do with them first:

```js
const r = await local.signOut();
if (!r.signedOut) {
  // r.unsent lists the writes still waiting. Ask the reader, then:
  await local.signOut({ unsent: "send" }); // or "save", or "discard"
}
```

- `"send"` sends them first. When some cannot be sent, such as while offline, nothing is deleted and `signOut` resolves to `{ signedOut: false, unsent }` again.
- `"save"` gives the reader a JSON file naming each write and its id, then signs out. Pass `save(file)` to handle the file another way.
- `"discard"` drops them.

Signing out deletes that account's database and the caches named for it, and the account's other open tabs close their copies. Other accounts, other sites on the same address, and the app's cached files are left alone. The design's "Signing out" section has the details.

## Attach a file to an offline write

A page whose rows name a file, such as a message with a photo, passes an upload handle to `site.openLocal()` and gives each file with its write. The handle has the shape `site.use("upload")` returns, so a page on a copy with the `upload` feature passes that handle as it is:

```js
const { handle } = await site.use("upload");
const local = await site.openLocal({ account, send, upload: handle });
await local.add({ collection: "photos", kind: "append", fields: { caption }, files: { photo: file } });
```

The outbox keeps the file in the browser under its SHA-256 and sends it before the row. The row is sent only once the host has answered with its reference for the file, and its `photo` field holds that reference. A failed upload is tried again, and the row waits. A file larger than 32 MiB, or one the browser says it has no room for, is refused when the reader adds it. The browser deletes its copy once no unsent write names the file.

A file saved at sign-out is named by its SHA-256 in the saved JSON, but the JSON does not hold the file's bytes.

This is checked only against the local stand-in host in `tests/browser/`. Whether a Claude artifact or a ChatGPT Site takes an upload from a page that was offline, and keeps it under the same reference, has not been checked on a live host.

## How an offline page works

1. **The app opens from a cache.** A service worker keeps every file of one build. A new build replaces the cache only after all of its files are stored, so a page never mixes two builds.
2. **Writes wait in an outbox.** Each write gets an id when the reader makes it. The outbox survives a reload, and the page sends its writes in order when the network returns. With several tabs open, only one sends.
3. **The host stores each write once.** A write that arrives twice, because an answer was lost, is stored once. This is why the id is chosen in the browser and never changes.
4. **The page catches up after a cursor.** It asks the host for rows changed since the last position it read. Positions come from the host, never from the reader's clock.
5. **A file goes before the row that names it.** The host stores each file once, and no row reaches the host naming a file the host does not hold.
6. **A conflict is shown, not lost.** When a reader changes a row, such as a channel's topic, that someone else changed in the meantime, the host refuses the change and the page shows both versions so the reader can choose.
7. **Rows reach git as before.** `sitesync pull` reads an offline write only after its host stored it, and merges it like any other row. A write still in a reader's outbox is not in git yet.

## Things a site owner should know

- **Safari can delete a site's local data** after 7 days without a visit, unless the reader added the app to the home screen. Unsent writes are deleted with it, so tell readers to add the app to the home screen if they rely on offline use.
- **Sites under one Pages address share browser storage.** An offline page names its storage after its site, so signing out of one site leaves the others alone.
- **Signing out deletes the account's local data**, after the page offers to send unsent writes or save them to a file. A saved file is for the reader; sitesync never imports it into git, because the file cannot prove who wrote it.
- **A device that stays offline keeps its copy readable** to anyone who holds it until the page goes online again. Keep sensitive collections out of the offline store if readers share devices.
- **Background Sync works only in Chromium browsers.** A page sends its outbox when it opens, when the network returns and when the tab comes back into view, so it does not depend on Background Sync.

## When to use a CRDT instead

A conflict-free replicated data type (CRDT), such as Automerge or Yjs, merges edits that several people make to the same document at the same time, even offline. Messages, comments and ratings do not need one: each row has one author. Consider a CRDT only for something like a shared note that several readers edit together, and keep it out of the collections sitesync brings into git, because sitesync cannot check what a CRDT stores. The design's section "When a CRDT is worth it" gives the full conditions.
