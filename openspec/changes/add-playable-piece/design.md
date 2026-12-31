# Design

## Context

`site:build` copies a demo's folder, except `data/`, `records/`, `dist/`, `.sitesync/` and `worker/`, into `dist/<copy>/` (for the ChatGPT copy, `dist/chatgpt/dist/` beside `.openai/hosting.json`). It never changes file bytes other than rewriting `../shared/` links and adding `<meta>` tags to pages. The Claude adapter refuses a build with a type outside `SERVED_TYPES` (`crates/sitesync-claude/src/artifact.rs`), and `sitesync check --adapters` checks a copy's build against what each adapter's `describe` reports. CI runs neither on any demo's Claude or ChatGPT build. `docs/static-sites.md` already has a table of what each host takes, with sources.

The browser tests in `tests/browser/` drive an installed Chrome over the DevTools protocol with Node's own WebSocket, and refuse any request off this machine.

## Goals / Non-Goals

**Goals:**

- A demo whose piece needs several modules and binary files, playable on all three copies.
- One CI task that proves each copy's build carries those files and runs the piece from them.

**Non-Goals:**

- Publishing to a real host, or reading a host's live behaviour. The check serves each build the way the docs and adapters record the host serving it.
- Saving rows. The piece keeps no data, so the demo declares no collection; the other demos already cover rows.
- The ChatGPT Worker build (a site with `worker/ai.js`). The piece needs no server route, so its ChatGPT copy is a static Site.

## Decisions

### A new demo, `site/piece`, not an extension of `site/game`

The game demo's page is about rows (scores and tips) on three copies. A separate demo keeps the piece and its note on one short page, close to the "note beside a playable thing" shape of the background idea, and lets the check name one demo. Alternative: add a second module and assets to the game. Rejected because a failure would then mix row behaviour with file delivery.

### A canal lock, turn-based

The reader fills or drains the lock chamber one step at a time and opens a gate only when the water on both sides is level. A wrong move plays a low knock; an opened gate plays a chime; the boat, a PNG sprite, moves through. Turn-based rules make the piece playable with keys or buttons and let the test play it to the end without timing. The rules live in their own module with no DOM, so `node --test` covers them.

Files: `piece.js` (page wiring and drawing), `lock.js` (rules), `sound.js` (loads and plays sounds), `piece.css`, `assets/boat.png`, `assets/chime.wav`, `assets/knock.wav`.

### WAV and PNG, written by a generator with Node's standard library

`.mise/lib/piece-assets.mjs` draws the boat into a pixel buffer and writes PNG with `node:zlib` (deflate and `crc32`), and synthesizes the two sounds as 16-bit mono PCM WAV. `mise run site:piece-assets` writes the files; `--check` compares them with the committed bytes, and CI runs the check. WAV needs no encoder; both types are on every host's list. Alternatives: MP3 or OGG would be smaller but need an encoder package.

### The page decodes its files on load and says so

`piece.js` sets `data-piece` on `<body>` to `ready` once the modules ran, the image decoded and both sounds decoded through Web Audio, or to `failed:<file>` naming the first file that did not load. Decoding needs no user gesture, so the test can read it without a browser flag. Playing a sound before the reader's first gesture is left to the browser: the piece counts each sound it asks to play in `data-sounds`.

### The home link names the Pages address

The other demos link to the home page with `../`. On an exact-path host the link check reports that link as one that climbs out of the build, and a Claude artifact or a ChatGPT Site holds no home page above the demo. The piece links to the home page by its full Pages address, so its Claude build passes `check --adapters`. Alternative: have `site:build` rewrite `../` for the Claude and ChatGPT copies. Left to its own change, since it changes every demo's build.

### One task, `browser:piece`, that serves each build like its host

`tests/browser/piece.mjs`:

1. Runs `site:build` for `pages`, `claude` and `chatgpt` (with a fake project id), writing into `site/piece/dist/`, the folder `check --adapters` reads.
2. Runs `sitesync check site/piece --adapters FILE`, where FILE names copies of the three adapter programs placed in a scratch folder under `~/.cache`, since sitesync refuses a program inside the checkout. Only `describe` runs; no adapter reaches a host.
3. Compares each build's piece files with the committed ones.
4. Serves each build from a small `node:http` server: Pages below `/sitesync/piece/` with `x` finding `x.html`; the ChatGPT static build at the root the same way; the Claude build only at exact paths below `/_f/<version>/`, with `index.html` inside the newest skeleton in `WRAPPERS` in `crates/sitesync-claude/src/host.rs`, read from that file so the test follows it.
5. Opens each copy with the shared driver, waits for `data-piece="ready"`, plays the lock to the end, and checks that every request got a 200 answer.
6. Builds a broken copy without `lock.js` and checks that the test's own check reports it, so the check cannot pass by accident.

Alternative: serve with `sitesync-fake-sync-host`. Rejected because it serves no `.wav` type, no prefix and no skeleton, and the piece needs no row routes.

## Risks / Trade-offs

- [The emulated hosts drift from the real ones] → The Claude skeleton is read from `host.rs`, which the adapter keeps current; the path rules are the ones `docs/static-sites.md` records with their date. A live check stays outside CI, by the repository's rules.
- [Binary files grow the repository] → The generator keeps the three files under 40 KB together, and the check fails when the committed bytes differ from its output.
- [Headless Chrome decodes audio differently on Linux runners] → The test checks decoding through Web Audio, which hosted Ubuntu Chrome supports; it does not need an audio device.
