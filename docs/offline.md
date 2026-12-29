# Offline use

sitesync is building offline support in steps. Today a page can open with no network, keep a reader's writes and attached files until the network returns, and sign a reader out without losing them. This guide says what each host allows, what is still unknown, how to make a page open offline, and the contract sitesync follows for pages that keep working without a network. The plan and its sources are in the [offline sync design](../openspec/changes/add-offline-sync-contract/design.md), and the requirements in the [offline-sync spec](../openspec/changes/add-offline-sync-contract/specs/offline-sync/spec.md).

## What each host allows

| | GitHub Pages | ChatGPT Site | Claude artifact |
| --- | --- | --- | --- |
| Open the app with no network | Yes, by the service worker specification, and the app shell passes the local test; not yet tried on a live Pages site. | Unknown. | Unknown, and unlikely: the artifact runs inside claude.ai, so it cannot be installed as an app. |
| Queue a reader's writes offline | Only as an issue form to open later, because Pages stores no rows. | Yes, once the Site's own server code keeps the write contract below. [The offline write and read routes](adapters.md#the-offline-write-and-read-routes) describes that code and a sample, checked only on this machine. | Partly: a repeated write is harmless, but two devices of one reader can overwrite each other's changed rows. |
| Install as an app | Yes. | Unknown. | No. |

"Unknown" means no public document or test in this repository settles it. The design lists the check that would settle each one.

A self-hosted Cloudflare deployment, where the owner controls the server code and response headers, can meet every part of the contract. sitesync has no adapter for it yet.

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
