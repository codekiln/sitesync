# Design

## Decision

sitesync makes a page work offline with a plain replication contract, not with a CRDT:

1. **App shell.** A service worker caches one build's files, named by the build's stamp, and swaps to a new build only after all of its files are cached.
2. **Local store.** IndexedDB holds the rows the page last read, a cursor per collection, and the outbox. Each account's data lives in its own database, named by site and account, so a sign-out deletes one database and nothing else.
3. **Outbox.** Every write gets a mutation id when the reader makes it. The outbox keeps writes across reloads and sends them in order. One tab per account sends, chosen with the Web Locks API, and the other tabs hear about confirmed writes through BroadcastChannel.
4. **Host contract.** A host applies a mutation id at most once. It returns rows changed after a cursor taken from its own sequence. For a `state` row, it applies a change only against the version the writer saw, and otherwise returns its current row so the page can show the conflict.
5. **Git is unchanged.** An offline write reaches git only after its host stored it and `sitesync pull` read it. The row merge, the data repository and the core keep every rule they have.

Where a host cannot give a guarantee, the page still runs online and says what it cannot do offline. No host-specific behavior is hidden behind the contract. The `offline-sync` spec states the contract as requirements, and its scenarios are the conformance fixture.

CRDTs (Automerge, Yjs) are the right tool only for one row that several people edit at once while offline, such as a shared document's text. That case is outside sitesync's row model today. A site that needs it keeps the CRDT inside its own page and host. See [When a CRDT is worth it](#when-a-crdt-is-worth-it).

## Context

See proposal.md for why. What shapes the approach:

- **One origin per row.** The design report's invariants say a host's store is an inbox, every row has one origin, and only a pull from that host changes that host's rows. `pull` stamps the origin itself (`row-merge`: "The core stamps the origin"). Two hosts never edit the same row, so the merge has no conflict to resolve. The report lists "merging concurrent edits to one row" as out of scope.
- **Two collection kinds.** `append` rows are added and stay. A `state` pull replaces that host's rows, but only after a complete read, behind a removal guard. Tombstones keep removed rows out.
- **How each write host stores rows today** (from `docs/adapters.md`):
  - *Claude artifact:* one document per reader, `readers/<reader id>`, holding a list of rows per collection. The page reads the whole document, changes one list and writes the document back. Rules let a reader write only their own document.
  - *ChatGPT Site:* one D1 table, `rows`, keyed by `(collection, id)` and written by the Site's own Worker. The Worker takes the author from the `oai-authenticated-user-id` header and is told to write with `INSERT … ON CONFLICT DO UPDATE`.
  - *GitHub Pages:* no row store. Readers add rows through issue forms.
- **Shared origin on Pages.** Every site under one Pages address shares one web origin (`docs/adapters.md`, "Where each site goes"), so they share IndexedDB, Cache Storage and localStorage.
- **Build stamp.** `sitesync stamp` writes `sitesync-build.json` with a version and a source commit (`build-stamp`), which gives each app shell a name.
- **Uploads are content-addressed.** An `image` value in git is `<sha256>.<ext>` (`docs/rows.md`, "Image values"), and a media store keeps files under the same names.
- **The core stays as it is.** It opens no connection, reads no clock and uses no crate. Everything below lives in the browser module, `site/shared/sitesync.js`, and in each host's own server code or store.

## Evidence

### What the platform guarantees

Checked against primary sources on 2026-12-28.

| Feature | What the sources say | Sources |
| --- | --- | --- |
| Service worker | Needs a secure context (HTTPS, or `localhost`). Its widest scope is the folder its script is in, unless the script's response carries `Service-Worker-Allowed`. A script or scope from another origin is refused. | [Service Workers](https://w3c.github.io/ServiceWorker/), [MDN `register`](https://developer.mozilla.org/en-US/docs/Web/API/ServiceWorkerContainer/register) |
| Sandboxed frames | A frame sandboxed without `allow-same-origin` has an opaque origin. Its active service worker is null, and the Storage Standard gives an opaque origin no storage key, so it has no IndexedDB, Cache Storage or localStorage. The exact error is not specified. | [Service Workers §2.5.1](https://w3c.github.io/ServiceWorker/), [Storage: obtain a storage key](https://storage.spec.whatwg.org/), [MDN `iframe`](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/iframe) |
| Storage partitioning | A frame from another site gets storage keyed by its origin and the top-level site: Chrome since 115, Firefox since 103, Safari with a separate partition at 10% of the origin's quota. In Chrome this covers IndexedDB, Cache Storage, service workers, BroadcastChannel and Web Locks. | [Chrome](https://developer.chrome.com/docs/privacy-security/storage-partitioning), [Firefox](https://developer.mozilla.org/en-US/docs/Web/Privacy/Guides/State_Partitioning), [WebKit](https://webkit.org/blog/14403/updates-to-storage-policy/) |
| One quota per origin | IndexedDB, Cache Storage and service worker registrations sit in one storage bucket with one quota. A bucket is `best-effort` unless `navigator.storage.persist()` makes it `persistent`, and best-effort buckets are cleared first under storage pressure. `estimate()` reports usage and quota. | [Storage Standard](https://storage.spec.whatwg.org/) |
| Safari eviction | Safari deletes all script-writable storage, service worker registrations and caches included, after 7 days without user interaction. A web app added to the home screen is exempt. Since Safari 17 an origin may use up to 60% of the disk in the browser, and `persist()` is supported, granted by heuristics such as running from the home screen. | [WebKit tracking prevention](https://webkit.org/tracking-prevention/), [WebKit storage policy](https://webkit.org/blog/14403/updates-to-storage-policy/) |
| Background Sync | `SyncManager` ships in Chromium only. Firefox and Safari have none. Periodic Background Sync is Chromium-only and experimental. | [MDN Background Synchronization](https://developer.mozilla.org/en-US/docs/Web/API/Background_Synchronization_API), [MDN Periodic Background Sync](https://developer.mozilla.org/en-US/docs/Web/API/Web_Periodic_Background_Synchronization_API) |
| Several tabs | BroadcastChannel and Web Locks are in Chrome, Firefox and Safari 15.4 and later. | [MDN BroadcastChannel](https://developer.mozilla.org/en-US/docs/Web/API/BroadcastChannel), [MDN Web Locks](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API) |
| Clearing site data | The `Clear-Site-Data` response header clears an origin's storage, caches or cookies. It is honored only over HTTPS and only on responses a service worker did not serve. Safari supports `"storage"` from 17. | [Clear Site Data](https://w3c.github.io/webappsec-clear-site-data/), [MDN](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Clear-Site-Data) |

### What each host allows

UNKNOWN means no primary source and no fixture in this repository proves the fact. Each UNKNOWN names the live check that would settle it; this change ran none. A fixture result says what an adapter does with such rows, not what the live host stores.

| Question | GitHub Pages | ChatGPT Site | Claude artifact | Cloudflare, self-hosted |
| --- | --- | --- | --- | --- |
| Served over HTTPS? | Yes, for `github.io` sites ([docs](https://docs.github.com/en/pages/getting-started-with-github-pages/securing-your-github-pages-site-with-https)). | UNKNOWN in docs; open a Site and read its address. | Yes. The viewer loads each artifact from a sandboxed `*.claudeusercontent.com` origin ([Claude Code artifacts](https://code.claude.com/docs/en/artifacts)). | Yes. |
| Top-level page or frame? | Top level. | UNKNOWN. Open a Site and check `window.top === window`. | A frame on claude.ai, by the "sandboxed origin" wording; the docs do not say "iframe", so the frame's `sandbox` flags are UNKNOWN. Read `self.origin` and the frame's sandbox from inside a published artifact. | Top level. |
| Can a service worker register? | Yes by the spec: a project site's script at `/<repo>/sw.js` gets scope `/<repo>/`. One site's worker can be scoped to its own folder, `/<repo>/<site>/`. | UNKNOWN. Register a worker from a Site and read its scope. | UNKNOWN. With an opaque origin it cannot; with `allow-same-origin` it can, partitioned under claude.ai. Register one from an artifact. | Yes. |
| Can the app be installed? | Yes, as a top-level HTTPS site with a web app manifest. | UNKNOWN, depends on the two rows above. | Not as itself: the page a reader opens is claude.ai, not the artifact. | Yes. |
| Can the site set response headers? | No. GitHub's docs offer no way to set headers; a CSP can come only from a `<meta>` tag. | UNKNOWN for static files. Worker routes set their own headers. | No. The host sets a strict CSP that allows scripts from six CDN hosts and refuses `fetch` to the site's own API. | Yes, with `_headers` for static files ([Workers](https://developers.cloudflare.com/workers/static-assets/headers/)), and in code for Worker routes. |
| Where do rows go online? | Nowhere; issue forms only. | D1, through the Site's Worker (`docs/adapters.md`). | The artifact's database, one document per reader. | D1 or a Durable Object ([Durable Objects](https://developers.cloudflare.com/durable-objects/)). |
| Can the host keep the contract? | No writes, so no outbox to send. An offline write can only become a filled-in issue form link the reader opens later. | Yes, in the Worker: `INSERT … ON CONFLICT DO NOTHING` on the mutation id, a version column for `state`, a sequence column for the cursor. `sitesync-chatgpt` pulls the same rows and fields from a `rows` table with added `version` and `seq` columns (fixture, see [Fixture results](#fixture-results)). A sample Worker route keeps the contract against the local fixture (see [The ChatGPT Site Worker route](#the-chatgpt-site-worker-route)). Whether a live Site's Worker can add and fill them is UNKNOWN; publish a Site whose Worker does, and pull from it. | Partly. Writing rows by id into the reader's document makes a repeat harmless. A version key the page writes in a row, such as `_version`, never becomes a field and never costs the row (fixture, after the fix in [Fixture results](#fixture-results)). Whether the page's database offers a conditional write is UNKNOWN, so two devices of one reader can overwrite each other's document. Check the artifact runtime's database calls for a version or precondition. | Yes, fully; the reference host for the fixture. |
| Is storage kept? | Shared with every other site under the same Pages address. Safari's 7-day rule applies unless the app is on the home screen. | UNKNOWN beyond the platform rules. | Partitioned under claude.ai if available at all; never installable, so Safari's 7-day rule always applies. | Platform rules only. |

A self-hosted Cloudflare deployment has no sitesync adapter today. It appears here because its owner controls headers, origin and server code, which makes it the host where every requirement can be met and the fixture's fake host can be modeled on it.

### A local probe

`probe/` in this change holds a synthetic page that tries each offline API in four frames: same-origin, cross-site, cross-site sandboxed with `allow-same-origin`, and cross-site sandboxed with `allow-scripts` only. `probe/run.cjs` says how to run it. On 2026-12-28, headless Chrome 159 on `localhost` reported:

- The `allow-scripts`-only frame had origin `null`. IndexedDB, Cache Storage, localStorage, service worker registration and Web Locks all threw `SecurityError`; `navigator.storage` calls threw `TypeError`. BroadcastChannel could be constructed, but with no storage and no worker it cannot carry an outbox. This matches the specifications, and shows what a Claude artifact gets if its frame is sandboxed that way.
- The two other cross-site frames could use every API.
- The probe could not show storage partitioning: the cross-site frames read a value written at the top level of their own origin, even with Playwright's `--disable-features` list removed. Some other automation default likely turns partitioning off. The design relies on the vendor documents above for partitioning, not on this probe.

### Fixture results

Group 2's synthetic fixtures check what each adapter does with the extra data the contract adds to a row. They use made-up rows and say nothing about what a live host stores or accepts.

**ChatGPT Site: `version` and `seq` columns (task 2.1).** `crates/sitesync-chatgpt/tests/fixtures/rows-with-version-columns.json` holds three rows from a `rows` table with `seq` as its first column and `version` among the others; `rows-without-version-columns.json` holds the same rows without them. The adapter reads both into the same protocol rows, ids and next page, and a full `pull` writes the same `comments.jsonl` and `ratings.jsonl` from each, with no row skipped and neither column in git. The adapter checks that its seven columns are present and ignores any other column except `schema`, so no change was needed. Tests: `rows::tests::version_and_seq_columns_leave_the_projected_rows_unchanged` and `a_rows_table_with_version_and_seq_columns_pulls_the_same_rows` in `tests/e2e.rs`.

**Claude artifact: a version key in a row (task 2.2).** `crates/sitesync-claude/tests/fixtures/builtin-db-list-row-version.txt` holds one reader's document, in the built-in tools' listing form, with two rows: one with `"_schema": 1` and `"_version": 3`, one with `_schema` alone. Before the fix the adapter failed the check:

- `_version` became a field of the pull row: `{"_version": 3, "text": "A made-up note that carries a version."}`. The row was kept. The core drops undeclared fields, so git would not have changed, but the adapter broke the rule that only the declared fields and `_schema`'s number come from a row.
- A `_` key holding a list or object cost the row: `reader u_a: row m1's _seen is not text, a number or true/false`. A page that kept a structured version there would have lost every row it wrote.

The fix, in `crates/sitesync-claude/src/rows.rs`, skips every key that starts with `_`, as it already skipped `_schema`. No manifest field can start with `_`, since a field name starts with a lowercase letter, so no declared field is lost. The `claude-adapter` delta spec in this change states the rule. Tests: `builtin::tests::a_version_key_the_page_writes_never_becomes_a_field_and_keeps_the_row` and `rows::tests::a_page_key_holding_a_list_or_object_neither_becomes_a_field_nor_costs_the_row`.

The recorded listing in `builtin-db-list.txt`, made with `mise run fixtures:redact`, shows each document with a `"version"` number and an `updatedAt` time beside its `data`. That shows the listing reports a version per document; it does not show that a write can be made conditional on it, which stays UNKNOWN.

## Decisions

### D1. Replicate with an outbox and a cursor, not a CRDT

The page keeps an outbox of writes and reads changes after a cursor. A CRDT library would give every device a full replica that merges with any other.

| | Outbox and cursor | CRDT (Automerge, Yjs) |
| --- | --- | --- |
| Fits one origin per row | Yes: a write goes to one host, which stores it as that host's row. | It replaces rows with one shared document that every replica edits. |
| What the host stores | Ordinary rows the adapters already read. | An opaque binary history, or rows rebuilt from it. |
| What git sees | The same rows `pull` checks today: declared fields, length and pattern, the email mask. | A blob the core cannot check without a CRDT implementation, which breaks the std-only rule and the field checks. |
| Concurrent edits to one row | A `state` write is refused when its row changed, and the reader picks. | Merged automatically, character by character for text. |
| Size in the page | A few hundred lines in the browser module, no package. | Automerge is a Rust core shipped as WebAssembly; Yjs is a JavaScript package. The browser module uses no package today. |
| Sync protocol | Two calls: send writes, read after a cursor. | Automerge exchanges heads and Bloom-filter summaries, and its docs now use the Subduction protocol; Yjs exchanges state vectors and missing updates ([Automerge](https://automerge.org/docs/reference/subduction/), [Yjs](https://docs.yjs.dev/api/document-updates)). |

The outbox fits the rows sitesync already has, keeps every check the core makes, and needs no package. The conflicts it leaves are rare in sitesync's collections: `append` rows have none, and a `state` row is usually one reader's own setting.

#### When a CRDT is worth it

A CRDT pays for itself only when all of these hold:

- several people edit **the same row** (or document) at the same time, often offline;
- picking one version would lose real work, such as two people editing one paragraph; and
- the result needs no row-level check in git, or the site accepts storing it as an opaque value outside sitesync's field rules.

A collaborative messenger meets none of these for its messages, which are `append` rows with one author each. It might for a shared, editable channel description or a shared note. Such a field should stay host-only (`reach: host`) or become `append` rows of edits, until a later change designs a field type for it.

### D2. Cache the app shell by build

The service worker caches every file of the build that the page loaded, under a cache named `sitesync:<site>:<build version>`. It installs a new build's cache completely before it takes over, and on activation removes only caches whose name starts with `sitesync:<site>:`. Navigations are served from the cache first, so a page opens offline. The rows snapshot the build ships is part of the build; live rows come from the local store.

Alternative: network-first navigation with a cache fallback. Rejected because on a slow airport connection it waits for a timeout before every open.

### D3. IndexedDB for rows, cursors and the outbox

IndexedDB is the only store that works in a page and in a service worker, holds structured data and files, and supports transactions. localStorage is synchronous, holds only text, and is missing in workers.

Each account gets one database, `sitesync:<site>:<account key>`, with object stores for rows (keyed by collection and id), the outbox (keyed by order), cursors, and pending uploads. The database records the manifest's schema number; when the page's schema differs, the page keeps the outbox, drops the cached rows and reads them again.

### D4. One sender, many tabs

A tab sends the outbox only while it holds the Web Lock `sitesync:<site>:<account key>:outbox`, and posts each confirmed write on a BroadcastChannel of the same name. Both APIs ship in every current engine. Where they are missing, duplicate sends are still harmless, because the host applies each mutation id once (D5).

The page sends when it loads, when the browser reports it is online, when the tab becomes visible, and after each new write. Background Sync is used only where it exists, as an extra trigger, never as the only one, because Firefox and Safari lack it.

### D5. Mutation ids and the host's write contract

A mutation id is 128 random bits from `crypto.getRandomValues`, written as letters and digits. It is chosen once, when the reader writes. For an `append` row it is the row's id on the host, so a repeat delivery writes the same primary key and changes nothing.

For a `state` row, the row's id is its key, such as the channel, and the write carries `base`, the host version the page last read. The host applies the write only if the row's version is still `base`, and otherwise answers with its current row. Hosts map this as follows:

- **ChatGPT Site and Cloudflare:** a `version` integer and a `seq` column filled from a counter, both set by the Worker, never by the page. `ON CONFLICT DO NOTHING` for `append`; `UPDATE … WHERE version = ?` for `state`.
- **Claude artifact:** rows are merged into the reader's document by id, so replaying a write is harmless. The document has no version that the page can test today (UNKNOWN), so the page re-reads its document after each write and re-sends any outbox row it does not find. For `append` rows this converges; for `state` rows written from two devices it can lose one version, which the page reports as a limit on this host.

The ids stay within what the adapters accept: letters, digits, `_` and `-`, at most 64 characters.

### D6. Read after a cursor

A cursor is opaque to the page and has two parts: the store's identity and a position in the host's own sequence. Reading after a cursor returns changed rows in sequence order and a new cursor. When the store's identity differs, as after a copy is published to a new Claude artifact and refilled with `plan --restore`, the host refuses the cursor and the page reads from the start. Cursors never use the reader's clock, so a laptop with a wrong time cannot skip rows.

On the Claude artifact the page reads documents directly, so the cursor is a list of documents it has seen and their contents' hash; on Pages there is nothing to read live, and the page uses the build's snapshot.

### D7. Conflicts are shown, not resolved silently

A refused `state` write stays in the local store marked as a conflict, beside the host's current row. The reader can send it again against the current version, or discard it. The host never applies last-writer-wins on its own, because the reader on the losing device would never learn their change was dropped. Across hosts nothing changes: a reader's rows on two hosts are two rows, and the page decides what to show, as the design report describes.

### D8. Account-scoped storage and sign-out

The account key is the SHA-256 of the host's opaque author id, so the database name does not reveal the id. The page opens only the signed-in account's database. On sign-out, or when the host reports a different account, the page:

1. offers to send unsent writes, or to save them to a file;
2. deletes that account's database; and
3. deletes cached responses that held that account's private rows.

It does not use `Clear-Site-Data`: GitHub Pages cannot send the header, and on a shared Pages origin it would erase every other site too. Cached app-shell files hold no account data, so they stay.

A device that is offline cannot learn that a session ended elsewhere. Anyone holding the device can read the local copy until the page next goes online. A site whose readers share devices should keep sensitive collections out of the local store; the guide says so.

### D9. Uploads are sent first, by content hash

A pending upload is stored in IndexedDB under its SHA-256. The outbox sends the file first, records the host's reference for that hash, and only then sends the row naming it. A repeated upload with the same hash is answered with the existing reference, where the host can look one up. Files take most of the quota, so the page checks `navigator.storage.estimate()` before it accepts a large file offline, and refuses with the reason when space is short.

### D10. Backup and restore

The local store is a cache, never a backup. Git and the data repository's backup stay the record (`data-backup`). The one thing only a browser holds is an unsent write, which is why sign-out offers to save it to a file.

That file is for the reader to keep or send again from the same account. sitesync does not import it with `pull --from COPY FILE`: the file's author cannot be checked, so importing it would let anyone write rows in another reader's name.

After `plan --restore` refills a host, the store's identity changes (D6) and every page reads again from the start. A page's outbox still holds its writes and sends them to the new store.

### D11. The conformance fixture

The `offline-sync` scenarios become one fixture that runs a synthetic page in a headless browser against a fake host, offline and in CI. It needs:

- a fake host that keeps the contract and can be told to drop an answer, deliver a write twice, change a row behind the page's back, or change its store identity;
- a test page built with the browser module, writing made-up messages and settings;
- a browser driver that can switch the network off, reload, open a second tab, and sign out.

The fake host must be std-only Rust, like the fake adapter, so it adds no dependency to the workspace. The browser driver is the part that may need a package; it runs outside the Rust workspace, and the task that adds it states its reason, as the repository's rules require. The same fixture, pointed at a real host's endpoint, is the live check for the UNKNOWN rows; that run happens outside CI, under `sitesync-live`'s rules.

#### The fake host

`sitesync-fake-sync-host` (task 3.1, `crates/sitesync/src/bin/sitesync-fake-sync-host.rs`) is the fake host. It is std-only Rust, keeps rows in memory, and listens on `127.0.0.1` alone, on a port the system picks unless `--port` names one. It prints `{"listening":"http://127.0.0.1:<port>"}` before it serves, so a driver reads the address from its first line. It opens no connection of its own.

The browser fixture drives it like this:

- **One origin.** `--site DIR` serves the test page's files from the same address as the calls, so the page needs no cross-origin rules, and a service worker may register, because `localhost` counts as a secure context.
- **The contract.** `POST /api/write` takes one write: `collection`, `kind` (`append` or `state`), `mutation`, `id`, `base`, `at` and `fields`. The writer comes from the `x-fake-author` header, never the body, as a real host takes it from its sign-in; a test signs in as another account by sending another header. A repeated mutation id answers `applied: false` with the row as the first delivery left it. A `state` write whose `base` is not the row's version gets status 409 with the current row. `GET /api/changes?collection=C&after=CURSOR&limit=N` reads after a cursor of the form `<store>:<seq>`; a cursor from another store gets status 409 and `stale_cursor`. Each row carries `version` and `seq`, as a ChatGPT Site's `rows` table would, and keeps any `_` key the page wrote in its fields, such as `_version`, as a Claude artifact page would.
- **Uploads.** `POST /api/upload?sha256=HEX` takes one file's bytes under the SHA-256 the page names, from the same `x-fake-author` writer. The first delivery stores the file and answers a reference, `fake-upload-` and the hash's first 32 digits; a later delivery of the same hash stores nothing and answers the same reference. `GET /api/uploads` lists each stored file with its bytes in hex. The host does not hash the bytes, since std-only Rust has no SHA-256; the photo case hashes them instead.
- **The switches.** The driver sets them with `POST /api/control`, between the browser's steps: `drop_answers` applies the next writes and closes each connection without an answer, `deliver_twice` handles each of the next writes twice, `fail_uploads` answers the next uploads with status 503 and stores nothing, `drop_upload_answers` stores the next uploads and closes each connection without an answer, `change` edits a row as another device would, and `new_store` becomes a new store with the same rows numbered again, so old cursors are refused. `GET /api/control` reads them back.
- **Breaking a rule on purpose.** `{"break": RULE}` makes the host break one rule of the contract, so a case can show it fails against a host that does not keep that rule: `apply_twice` stores a repeated mutation id as a second row, `read_from_start` ignores the cursor, `accept_any_store` reads another store's cursor as its own, and `ignore_base` applies a `state` write whatever version it names. `{"break": "none"}` keeps every rule again.
- **Into git.** With `--rows DIR` it rewrites `DIR/<collection>.jsonl` after each change, in the form `sitesync-fake-adapter` serves with `SITESYNC_FAKE_HOST`, without `version`, `seq` or `_` keys. A fixture case can then run `sitesync pull` through the fake adapter and check that a write delivered twice adds one row to git.

Its tests, in `crates/sitesync/tests/fake_sync_host.rs`, cover the contract, each switch and the requests it refuses, such as a path out of the site folder, an author in the body, or an `append` write aimed at a `state` row to skip its version check.

#### The browser driver

`tests/browser/driver.mjs` (tasks 3.3 and 3.4) is the driver. It starts the fake host with `--site`, launches an installed Chrome headless with a new profile in a throwaway folder under `~/.cache`, and sends Chrome DevTools Protocol commands over the WebSocket built into Node 24. `tests/browser/smoke-site/` is the synthetic page (task 3.2). `smoke.mjs` is the smoke case (`mise run browser:smoke`), `contract.mjs` holds the cases the host's contract decides (`mise run browser:contract`), and `outbox.mjs` the cases the page's outbox decides (`mise run browser:outbox`).

The steps the cases share, each one protocol command or a form on the page:

- **A profile.** `Target.createBrowserContext` gives each case storage of its own, as a fresh profile would, inside one Chrome.
- **A second tab on the same profile.** `Target.createTarget` in that context; the tabs share `localStorage`.
- **Network off and on.** `Network.emulateNetworkConditions` with `offline` for one tab; the page sees `navigator.onLine` change and gets the `offline` and `online` events.
- **Close and reopen a tab.** `Target.closeTarget`, then a new tab on the same profile, which finds what the closed tab saved.
- **Sign in as another account.** The page's sign-in form keeps the made-up account per tab, in `sessionStorage`, and sends it as `x-fake-author`.
- **The host's switches.** `POST /api/control` between steps.
- **Open a page offline.** `Profile.tab(url, { offline: true })` turns the network off before the page loads, so only the page's app shell service worker can answer it. With `ready: false` it returns even when the page could not open, with the browser's error, such as `net::ERR_INTERNET_DISCONNECTED`, in `Tab.navError`. `Tab.shellHeld()` waits until the test page's worker holds the build it opened.
- **Stop the service workers.** `Tab.stopWorkers()` sends `ServiceWorker.stopAllWorkers`, as a browser does to an idle worker, so the next request starts it with nothing in memory.
- **Attach a file.** `Tab.attach(selector, file)` picks a file on this machine in a file input, with `DOM.setFileInputFiles`.
- **Keep what the page saves.** `Profile.saveDownloadsTo(dir)` keeps every file a page gives the reader, with `Browser.setDownloadBehavior`.
- **Stay on this machine.** A tab that asks for any URL off `localhost` and `127.0.0.1`, other than `data:` and `blob:`, records a page error, so its case fails. This keeps the whole fixture offline: it needs no network beyond the loopback.

The test page keeps the signed-in account per tab in `sessionStorage`, and since task 4.3 the host rows and cursors it reads in the account's local database (see "Reading after a cursor" below). Since task 4.1 it opts in to the app shell service worker (see "The app shell" below).

#### The host-contract cases

`contract.mjs` (task 3.5) runs each case twice, each time against a new fake host and a new profile: against a host that keeps the contract, where it must pass, and against a host told to break the rule the case checks, where it must fail on that rule. A failure for any other reason, or a pass against the broken host, fails the run. All eight runs take about 7 seconds.

| Case | What it checks | The rule broken |
| --- | --- | --- |
| Duplicate delivery | With `deliver_twice` on, the page's write and its own resend of the same mutation id both answer success, the host holds one row, and `sitesync pull` through `sitesync-fake-adapter`, from the host's `--rows` files into a throwaway git repository, adds one row to git | `apply_twice` |
| Catching up after a flight | A laptop tab goes offline; a second tab signed in as another account writes 30 messages; when the laptop reconnects, its reads after its cursor return exactly those 30, in order, and the host's last cursor | `read_from_start` |
| The store was replaced | A tab saves its cursor and closes; the host becomes a new store; the reopened tab's old cursor is refused, and it reads the collection again from the start | `accept_any_store` |
| Two devices change one setting | A laptop tab changes a setting offline; the host's `change` switch stands in for the phone; on reconnect the host refuses the laptop's write, keeps the phone's row, and the page shows both values | `ignore_base` |

#### The outbox cases

`outbox.mjs` (task 3.6) holds the cases the page's outbox decides. Each failed until task 4.2 gave the browser module its outbox (see "The outbox" below); each is now required, and `expected-failures.json` lists none of them.

**Expected failures.** `tests/browser/expected-failures.json` lists, under each case file's name, each case that must fail today and the `offline-sync` requirement it must fail on. Every check in a case names the requirement it checks. `tests/browser/xfail.mjs` runs a file's cases and holds them to the list; `mise run browser:outbox` and `mise run browser:local`, both part of `mise run ci`, pass only when:

- each listed case fails a check of the requirement its entry names, and the run prints `xfail`, the requirement and what the page did;
- each case not listed passes; and
- every listed name is a case in its file, and every listed file is in `tests/browser/`.

A listed case that passes, or fails for another reason, such as a timeout, a page error or a check of another requirement, fails the run. Task 4.2 made the outbox cases required by deleting their entries.

| Case | What it checks | Requirement it failed on before task 4.2 |
| --- | --- | --- |
| A message written offline | A message written with the network off shows as not yet sent, with a mutation id a host accepts; a `sitesync:` IndexedDB database exists; nothing reached the host | Every write carries a mutation id chosen once |
| A retry keeps the id | With `drop_answers` on, the host applies the first delivery and the page never gets the answer; the page tries again, every attempt carries one mutation id, the host holds one row, and the page shows the message as sent | Every write carries a mutation id chosen once |
| A lost answer | The same lost answer, then the network goes off and on; the page sends the write again, the host answers `applied: false`, holds one row, and the page empties its outbox | A host applies each mutation id at most once |
| Reload while offline | Two messages written offline; the tab closes and the page reopens with the network still off; both show as not yet sent, and after the network returns both reach the host in the order written | The outbox survives a reload |
| Two tabs reconnect together | Two tabs of one account each write a message offline; both tabs show both as unsent; when both reconnect at once, the tabs send each write once between them, and both show both as sent | One sender per account and device |
| A write that never reached the host | A `sitesync pull` through the fake adapter while the message is unsent leaves git unchanged; after delivery one pull adds it, and a second pull adds nothing | An offline write reaches git only through its host |

Before task 4.2 every case stopped at its first check that needs the outbox: the send failed, the test page set `data-state="not-sent"`, and nothing kept the message. With the outbox each case runs to its end. Removing the Web Lock from the browser module makes "Two tabs reconnect together" fail, because both tabs send each write.

**What the cases read from the page.** After a write the test page sets `data-state` to `sent` or `unsent`, and shows a message in the outbox as `#messages li[data-from="outbox"]` whose `data-id` is its mutation id, which for an `append` row is also its id on the host.

**The outbox.** Task 4.2 added `site.openLocal({ account, send })` to the browser module. A page that never calls it opens no database and sends nothing, so existing sites are unchanged. Building it settled these points:

- **The page supplies `send`.** The module knows no host. `send(write)` delivers one write and resolves to the host's answer; an answer with `ok: true` removes the write from the outbox. An answer with `ok` false, such as a refused `state` write, keeps the write in the outbox marked `refused`, where the conflict view of task 4.3 finds it, and the sender moves on to the next write. When `send` throws, the write may or may not have arrived, so the sender tries again with the same mutation id.
- **Retries.** While the browser reports it is online, the sender tries again after 250 ms, 1 s and 4 s, holding the lock, then waits on a timer that doubles up to 30 s. It also sends when the outbox opens, on the `online` event, when the tab becomes visible, and when the page calls `flush()`.
- **The sender reads the outbox again under the lock** before each write, so a tab that waited for the lock finds the writes another tab already sent gone.
- **A mutation id is 32 hexadecimal digits**, the 128 random bits of D5, which every adapter accepts as a row id.
- **The database is created whole.** `sitesync:<site>:<account key>` gets its `rows`, `cursors`, `outbox`, `uploads` and `meta` object stores at version 1, so tasks 4.3 and 4.4 add no upgrade. The account key is the SHA-256 of the account id. When the manifest's `schema` differs from the one `meta` recorded, the rows and cursors are dropped and the outbox stays. Task 4.3 moved the test page's host rows and cursors into this database.
- **The test page sent its `state` setting outside the outbox** until task 4.3 moved it in, along with the conflict view (see "The conflict view" below).

**Reading after a cursor.** Task 4.3 added `catchUp(collection, read)` to the local store. Building it settled these points:

- **The page supplies `read`**, as it supplies `send`. `read({ collection, after, limit })` asks the host for one page and resolves to `{ rows, cursor, more }`, or to `{ stale: true }` when the host refused the cursor because it names another store. `after` is null for the first read. The module never makes or reads inside a cursor; it stores the host's.
- **Each page is stored with its cursor in one transaction**, so a read cut short by the network leaves rows and a cursor that agree, and the next `catchUp` goes on from that page.
- **A refused cursor starts the collection again from the start, once.** The first page from the start replaces the collection's rows in the same transaction as its cursor, so an offline tab never shows an empty collection between the refusal and the first new page. A second refusal in one call, or a refusal of a read from the start, is an error, so a broken host cannot keep the page reading forever. The outbox is untouched, and its writes go to the new store, as D10 says.
- **A confirmed write's row joins the rows read** in the transaction that removes it from the outbox, so a page that reads both never finds the write in neither place.
- **`catchUp` resolves to what it read**: the cursor it presented, the ids in the host's order, the cursor after them, and the refused cursor or null. The test page records each in `window.smoke`, and the host-contract cases read the stored cursor with `window.smoke.cursor(collection)`.

"Catching up after a flight" and "The store was replaced" in `contract.mjs` run through `catchUp`, and still fail against a host that breaks `read_from_start` or `accept_any_store`.

**The conflict view.** Task 4.3 added `conflicts()` and `resolve(mutation, choice)` to the local store, and moved the test page's channel setting into the outbox. Building them settled these points:

- **A refusal carries the host's row.** An answer with `ok` false keeps the write in the outbox marked `refused`, and the host's current row, the answer's `row`, joins the rows read in the same transaction. The page shows both from the local store, so the choice survives a reload, as "Conflict recovery" checks.
- **"mine" is a new write.** It gets a new mutation id and names, as its base, the `version` of the row the refusal returned. The refused write leaves the outbox in the same transaction the new one joins it. If the row changed again meanwhile, the host refuses the new write too, and the reader chooses again; nothing replaces a version its writer never saw.
- **"discard" sends nothing.** It removes the refused write; the host's row is already among the rows read.
- **Two changes to one row before either is confirmed are not a conflict.** Both name the version the page read. When the first is confirmed, the outbox moves the base of every later unsent change to the same row to the version the first made, in the transaction that removes the first. Without this the host would refuse the reader's second change as a conflict with their own first one. `browser:smoke` checks it, and fails when the base is left alone.
- **Another tab may settle a conflict first.** `resolve` reads the outbox under its transaction and does nothing when the refused write is gone; every tab hears `resolved` on the BroadcastChannel.

**Signing out.** Task 4.4a added `signOut({ unsent, save })` to the local store, and a sign-out to the test page. Building it settled these points:

- **The page asks; the module decides nothing alone.** Called with no `unsent` while the outbox holds writes, `signOut` deletes nothing and resolves to `{ signedOut: false, unsent }`, so the page can make the offer D8 asks for. `"send"` sends the outbox first and, when writes are still left, such as while offline, again deletes nothing. `"save"` hands a file to `save(file)`, by default a download, and `"discard"` drops the writes. A refused write counts as unsent: the reader has not settled it.
- **The saved file names the site and each write**, with its mutation id, collection, row id, base, fields and whether it was refused. It names no account. Its name keeps only the date's digits and dashes from the clock, so it cannot name a path.
- **Nothing is sent while the writes are saved or dropped.** `signOut` reads the outbox, saves, and deletes the database while holding the account's outbox lock, the one the sender holds, so no tab of the account sends a write that is also in the file.
- **Only this account's names are deleted.** The database `sitesync:<site>:<account key>` and any cache whose name is that name or starts with it and `:`. Other accounts, other sites on the origin and the app shell's `sitesync:<site>:<version>` caches stay; "Two sites on one origin" checks it, and fails when the sign-out deletes every `sitesync:` database.
- **The account's other tabs close their stores.** `signOut` announces `signed-out` on the BroadcastChannel before it deletes; a tab that hears it closes its store, so the deletion is not blocked, and the test page shows itself signed out. `browser:smoke` checks this with a second tab. The deletion's `versionchange` event can reach the other tab before the message does, and closing the store closes its channel, so a tab that hears a `versionchange` for a deletion (`newVersion` null) tells its page `signed-out` itself. Without this, `browser:smoke` timed out on the second tab in 2 of 6 runs made at once on one machine; with it, 6 of 6 passed.
- **A store closed under a running catch-up stops quietly.** `catchUp` resolves with `closed: true` instead of writing to a closing database, and every other method of a closed store throws a plain error. `browser:smoke` found the race: the page's `online` handler was catching up while the reader signed out.
- **A signed-out tab opens no store.** The test page keeps the signed-out state per tab, so a reload does not reopen, and so recreate, the account's database.

Breaking the module on purpose turned each account case red: deleting every `sitesync:` database fails "Two sites on one origin"; keeping the database fails "Sign-out with unsent writes" and "Another account signs in"; signing out without the offer fails all three; and one database for every account, kept at sign-out, fails "Another account signs in".

**Uploads.** Task 4.4b added an upload path to the outbox: `openLocal`'s `upload` option and `add`'s `files`. A page that passes neither uploads nothing, so existing pages are unchanged. Building it settled these points:

- **The page passes the upload handle its app already uses.** `upload` has the shape `site.use("upload")` returns and `site/photos` calls, `upload(file)` resolving to `{ id }`, so a page on a copy with the `upload` feature passes that handle as it is. The outbox adds a second argument, `{ sha256 }`, which a host may file the upload under; the Claude handle ignores it. The test page passes a handle of the same shape for the fake host.
- **A file joins the database with its write.** `add({ …, files: { photo: file } })` hashes each file before its transaction, then puts the file in `uploads`, keyed by its SHA-256, and the write in `outbox` in one transaction, so a write never names a file the browser lacks. The write keeps `files: { photo: <sha256> }` beside its `fields`; the reference goes into `fields` only when the row is sent.
- **The row waits for its files.** Before it sends a write, the sender uploads each file that has no reference yet and stores the reference on the file's record. A throw, or an answer whose `id` is empty, over 256 characters or holds a control character, may not have stored the file, so the sender tries again with the same SHA-256 and the same retry timing as a failed send, and the row is not sent. A reference once stored is not asked for again, so a second write naming the same file uploads nothing.
- **Refused for good means refused, not retried.** An upload rejected with `not_granted`, `too_large` or `not_declared` marks the write `refused`, like a host's refusal of the row, and the row is never sent. So does a write whose file record is gone. "mine" in `resolve` keeps the write's `files`; "discard" drops the files no other write names.
- **The browser drops a file once the host holds it.** The transaction that removes a confirmed write deletes each file no other write in the outbox names.
- **Refusals at `add`.** A write with files and no upload handle, a file over `MAX_UPLOAD_BYTES` (`too_large`), a file the browser has no room for by `navigator.storage.estimate()` (`too_large`), an empty file, a value that is not a file, a field name outside `[a-z][a-z0-9_]{0,63}`, and a name in both `fields` and `files`. `browser:smoke` checks each in Chrome's own IndexedDB, with a made-up send and handle.
- **A sign-out file names each file by its SHA-256 and holds none of its bytes.** A reader who saves unsent writes keeps the photo only if they still have it. Adding the bytes to the file is left for later.

The photo case passes, and its entry is gone from `expected-failures.json`. Breaking the module on purpose turned it red on "An upload is sent before the row that names it": sending the row first, naming the reference the host would give, and then uploading fails "the message row was sent before the host confirmed its photo"; dropping the retry, so a failed upload sends the row without its file, fails because the host stores no file.

What this proves, and only for the local fake host: the outbox sends a file before the row that names it, tries a failed or unanswered upload again while the row waits, and never sends a row naming a file the host has not confirmed. It says nothing about a real host. Whether a Claude artifact's `upload` works for a reader who was offline when they attached the file, and whether a ChatGPT Site can take an upload at all, have not been checked live; the fake host answers the same reference for a repeated hash, which D9 asks of a host only "where the host can look one up".

**The app shell.** Task 4.1 added `site/shared/sitesync-sw.js`, the service worker, and `site.openShell()` to the browser module. A page that never calls `openShell` registers no worker, so existing sites are unchanged; none of the demo sites in `site/` calls it. Building it settled these points:

- **A site opts in with three files in its build's root folder.** `sitesync-sw.js` holds one line, `importScripts("shared/sitesync-sw.js");`. It must sit in the site's folder because a worker's widest scope is the folder its script is in, and GitHub Pages cannot send `Service-Worker-Allowed` to widen it. `sitesync-shell.json` lists every file the page needs to open. `sitesync-build.json` is the stamp `sitesync stamp` writes. `openShell` registers `sitesync-sw.js?site=<site>` with the site's folder as its scope and `updateViaCache: "none"`.
- **The build's name is the stamp's `version`.** `git describe --tags --always` gives a different version for each source commit, and `site:build` stamps with `site/shared` as an input, so a change to the shared module also changes the version. A site with no stamp gets no worker: the install fails, and `openShell` resolves to `{ ok: false, reason }`.
- **The shell list is a file in the build.** The worker cannot list the host's files, and the stamp holds no file list. A file missing from the list is fetched from the network, so offline it fails; a listed file the host lacks makes the whole build fail to cache. Generating the list is the site's build's job; the test page's list is written by hand.
- **Caches.** Each build's files go in `sitesync:<site>:<version>`, as D2 says. The cache `sitesync:<site>:@current` names the build that is complete; `@` cannot appear in a version, so it never names a build. A restarted worker reads it, so a stopped worker still serves the last complete build.
- **A build is kept only whole and only from one publish.** The worker fetches the stamp, then the list and each listed file with `cache: "no-store"`, then the stamp again. It keeps the build only when every answer was a same-origin `200` with no redirect and the second stamp names the same version; otherwise it deletes the partial cache and tries again on the next page open. A host that publishes a new build while the worker is caching one therefore never mixes two builds in one cache. `@current` names the new build only after that.
- **An open page keeps its build.** The worker remembers which build it gave each page, by client id, and answers that page's later requests from the same cache, even after a newer build is complete. The browser case showed why: Chrome's per-tab network emulation does not reach the worker's own fetches, so the worker cached the new build while the tab was "offline", and without this the page's later `fetch("sitesync-build.json")` came from the new build. A real offline device cannot fetch the new build, but a slow connection can finish it mid-visit, so the rule stays. A build's cache is removed once no open page uses it.
- **Only this site's caches are removed.** Clean-up deletes only names that start with `sitesync:<site>:`, so `sitesync:smoke-b:…` survives a clean-up of `sitesync:smoke:`.
- **Requests the build does not list are left alone.** The worker answers only `GET` requests in its scope for files the page's build lists. Every other request, such as the host's `/api/` calls, goes to the network from the page, so the worker never changes how a write or a read behaves. Before the worker has read its caches after a restart it cannot tell, so it answers and falls back to the network.
- **Navigations are served from the cache first**, as D2 chose, and each navigation starts a check for a newer build. `openShell`'s `update()` asks for the check at once, over a `MessageChannel`.
- **Hostile input.** The stamp, the list and the files all come from the host. A version must match `[A-Za-z0-9._+-]{1,80}`; a listed path must be relative, with no `.` or `..` segment, no empty segment, no query, no backslash and no encoded `.`, `/` or `\`, and resolve inside the scope; the list holds at most 2000 files; the site name in the script's address must be a manifest name. `tests/js/sitesync-sw.test.mjs` names a test for each refusal.

What this proves, and only for the local fake host: on `localhost`, a secure context with one origin and no frame, Chrome registers the worker, opens the page offline from it after a new build was published, keeps one build per page, refuses a build with a missing file, survives a stopped worker, and leaves another site's caches alone. Each check was confirmed to catch its fault by breaking the worker on purpose: serving navigations from the network, dropping the per-page build, removing every `sitesync:` cache, keeping a partial build, naming a build current before it is cached, and ignoring a missing file each turn the case red. It says nothing about the hosts. Whether a ChatGPT Site is a top-level page on its own origin that may register a worker, and whether a Claude artifact's frame has a storage key at all, stay UNKNOWN in "What each host allows", with the live check that settles each; a GitHub Pages site is still "yes by the spec", not yet tried live.

**What the cases read from the driver.** `Tab.sentWrites()` lists every `POST /api/write` the tab sent, with its body and its answer or network error, so a case counts delivery attempts even when the host's answer was dropped. It sees requests a tab makes. If the browser module sends from a worker, the driver must attach to that worker too.

**Opening a page offline.** "Reload while offline", the smoke case and "Two sites on one origin" reopen the page with the network already off. Until task 4.1, `Profile.tab(url, { offlineFrom })` stood in for the app shell by answering the page's files from the site folder through the protocol's `Fetch` domain. The test page now opts in to the real service worker, so each of these cases waits with `Tab.shellHeld()` until the worker holds the build, and reopens with `Profile.tab(url, { offline: true })`. The stand-in is gone from the driver: no case needs it, and a case that opened from it would pass without a working app shell.

The probe used `playwright-core`. The driver does not, for three reasons:

- It would be the repository's first JavaScript package, with a `package.json`, a lockfile and an install step in CI. Today Node runs the browser module's tests with no package at all.
- Each step the fixture needs is one protocol command: `Network.emulateNetworkConditions` turns the network off, `Page.reload` reloads, `Target.createTarget` opens a second tab on the same profile, and `Storage.clearDataForOrigin` checks what a sign-out leaves.
- The protocol client is under 100 lines, and the smoke case runs in about 3 seconds.

The cost is that the driver has no automatic waiting or element selectors; each step waits for a condition the page sets, such as `data-state="ready"`. If the later cases need much more interaction than that, `playwright-core`, pinned and declared with its reason in `tests/browser/`, is the fallback.

The run stays on the machine: Chrome's background services are off, and its host resolver answers only `localhost` and `127.0.0.1`. The smoke case joins `mise run ci`, because GitHub's hosted Ubuntu runners include Chrome. Where Chrome is not installed, the task fails and names `SITESYNC_CHROME`, which points it at another Chrome or Chromium binary.

#### The local cases

`local.mjs` (tasks 3.7 to 3.9) holds the cases that the browser module's conflict view, account storage, uploads and app shell decide. Each is listed in `expected-failures.json` under `local.mjs` until the task named below makes it pass; task 4.3 made "Conflict recovery" pass, task 4.1 "Opening the app offline after an update", task 4.4a the three account cases and task 4.4b "A photo sent offline", and each deleted its entry, so the list is empty. The six take about 9 seconds.

| Case | What it checks | Requirement it fails on before its task | Task that makes it pass |
| --- | --- | --- | --- |
| Conflict recovery | After "Two devices change one setting", the laptop shows both topics and offers to send its own again or discard it; its version is still offered after the tab is reopened; choosing it sends a write against the phone's version, which the host applies | A refused write is shown, never dropped | 4.3 |
| Sign-out with unsent writes | A reader with one sent and two unsent messages signs out; the page offers to send or save them, and saving gives a file holding both mutation ids; afterwards no database, cache or `localStorage` key names the account or its key, and nothing more reached the host | Local data belongs to one account | 4.4a |
| Another account signs in | After the first account signs out, a second signs in with the network off, so anything shown beyond git's rows would come from local storage; the page shows none of the first account's host rows or unsent writes | Local data belongs to one account | 4.4a |
| Two sites on one origin | Two copies of the test page, sites `smoke` and `smoke-b`, under `/a/` and `/b/` on one host; signing out of `/a/` leaves every database and cache named `sitesync:smoke-b:`, the files those caches hold, and `/b/`'s unsent message unchanged | Local data belongs to one account | 4.4a |
| A photo sent offline | A message with a photo of made-up bytes, written offline; on reconnecting the host fails the first upload and loses the answer to the second; the page tries again, the host stores one file under the bytes' SHA-256, received twice, the row names the host's reference, no write of the message and no row naming a file was sent before the host confirmed that file, no host row names a file the host lacks, and the browser keeps no copy of the file afterwards | An upload is sent before the row that names it | 4.4b |
| Opening the app offline after an update | The page opens online as build `fake-build-1` and a service worker holds it; build `fake-build-2`, with a new row, replaces the files on the host; the page opened with the network off loads, and its HTML, script and `sitesync-build.json` all say `fake-build-1` and it shows no row of the new build | The app shell matches one build | 4.1 |

Before task 4.3 the conflict case stopped because the page offered no choice; it now runs to its end, and fails on its requirement when "mine" keeps the refused write's old base. Before task 4.1 the app-shell case stopped because no service worker held the page; it now passes, and its entry is gone from `expected-failures.json` (see "The app shell" below). Before task 4.4a the three account cases stopped because the page had no sign-out; they now pass (see "Signing out" below). Before task 4.4b the photo case stopped because the page had no way to attach a file; it now passes (see "Uploads" below).

**What the cases read from the page.** Tasks 4.1, 4.3, 4.4a and 4.4b wire the test page to the browser module so it keeps this markup:

- **Conflict.** `#conflict` keeps `data-host` and `data-mine`, and holds `button[data-choose="mine"]` and `button[data-choose="discard"]`. Choosing ends in `data-state="saved"`.
- **Sign-out.** A `#signout` button. With unsent writes the page sets `data-state="sign-out-offer"` and shows `#unsent-offer` with `button[data-offer="send"]` and `button[data-offer="save"]`; saving gives the reader a file that names each unsent write's mutation id. The page ends in `data-state="signed-out"`. Database and cache names follow D2 and D3, `sitesync:<site>:…`, and an account's names hold its key, the SHA-256 of its id, never the id.
- **Photo.** A file input `#photo` in the message form. A message row names its photo in a `photo` field holding the host's reference. The test site's manifest does not declare that field yet: an `image` field needs a copy whose adapter sends files, and `sitesync-fake-adapter` sends none, so the pull in "Duplicate delivery" would refuse it. The fake host does not check fields, so the case runs without it.
- **Build.** Each build carries its label in `<meta name="sitesync-label">`, in `sitesync-build.json`, as `site:build` writes them, and in `window.smokeBuild`, which the case writes into the test page's script. The stamp the case writes has `version` and `label`, as `sitesync stamp` writes them; the worker names a build by its `version`.

Task 4.4b tightened the photo case once the browser module let it run to its end: the fake host's upload switches now make it retry, and it checks the order of every write of the message, not only of writes that name a file.

#### The ChatGPT Site Worker route

Task 5.1 wrote the ChatGPT Site Worker's part of the contract in `docs/adapters.md`, "The offline write and read routes", and added a sample route, `tests/browser/sample-worker/sync.mjs`, in the Workers module form a Site's `dist/server/index.js` would import. The contract and the test page are unchanged. Building it settled these points:

- **One runner, the same switches.** `tests/browser/sample-worker/serve.mjs` runs the route on `127.0.0.1` and stands in for what a Site does around it: the sign-in header, D1, static files, and the fixture's switches under the fake host's names. `Host.start(dir, args, "sample-worker")` in the driver starts it in place of the fake host, so `contract.mjs` runs its four cases against both without a second harness. It needs no package: D1 is a stand-in on `node:sqlite`, which Node 24 includes, offering only the calls the route makes.
- **Identity is synthetic.** The runner drops every `oai-` header the browser sent and sets `oai-authenticated-user-id` from the test page's `x-fake-author`. The route reads the writer from that header alone and refuses a body that names one. A real Site must give that header from its own sign-in; the fixture cannot check that it does.
- **Breaks are in the route's code.** For the kept-and-broken runs, `break` loads a copy of `sync.mjs` with exact text replaced: skipping the record of applied ids and filing each append delivery under a new id (`apply_twice`), binding 0 for the cursor (`read_from_start`), dropping the store comparison (`accept_any_store`), and dropping `version = ?` from the conditional update (`ignore_base`). Each text must occur once in `sync.mjs`, or the runner stops, so a later edit cannot leave the route unbroken. All four cases fail on their rule against the broken copy.
- **Store identity is random.** The route chooses its store's identity once, with SQLite's `randomblob`, so "The store was replaced" now checks that the cursor's store part changed, not that it reads `fake-store-2`. `new_store` moves the rows to a new database in sequence order and forgets every mutation id, as a restore to a new Site would; the route still stores a repeated `append` delivery once, because its id is its mutation id.
- **"Duplicate delivery" checks the row too.** The case now also checks that the second delivery leaves the row as the first left it, with the same version, sequence and fields, as the requirement "A host applies each mutation id at most once" says. Both hosts pass.
- **Times.** The route stores the Worker's own times in `created_at` and `updated_at`, as the documented rows table says, and answers `created_at` as `at`; it does not store the page's `at`.

What this proves, and only on this machine: the route, run against a SQLite stand-in for D1, keeps the write, version and cursor rules the four host-contract cases check, and each case catches the route when its rule is broken. It says nothing about a live Site. Whether a Site's Worker can create and fill these tables, whether D1 runs a batch as one transaction as the stand-in does, and whether the Site gives `oai-authenticated-user-id` on every write, stay UNKNOWN in "What each host allows". The sample takes no uploads.

## Risks / Trade-offs

- [Safari removes a non-installed site's storage after 7 days without a visit] → The outbox is sent as soon as the page is online; the guide tells readers to add the app to the home screen, and the page shows unsent writes so a reader notices.
- [A Claude artifact may allow no offline storage at all] → The page detects it and runs online only, saying so. The messenger's offline promise is made for hosts where the fixture passes.
- [Two devices of one reader can overwrite each other's document on a Claude artifact] → Re-read after write keeps `append` rows; `state` rows are reported as a known limit until the runtime offers a conditional write.
- [Shared Pages origin] → Database and cache names carry the site, and the service worker's scope is the site's folder.
- [A reader's clock is wrong] → Ordering and cursors use the host's sequence; `created_at` stays the reader's own claim, as today.
- [The browser module grows] → The outbox is optional: a page asks for it, and pages that do not are unchanged.

## Migration Plan

None. This change adds documents and a spec, and changes no code, file format or host.

## Open Questions

None is codekiln's to decide. The UNKNOWN rows in "What each host allows" are facts to collect, and the tasks list the check for each.
