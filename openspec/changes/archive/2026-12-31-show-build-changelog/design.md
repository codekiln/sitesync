# Design

## Context

`sitesync stamp` (`crates/sitesync-sdk/src/stamp.rs`) writes `sitesync-build.json` and `sitesync-changelog.json`. `site:build --stamp` copies the label and commit into each page's tags, and `site/shared/sitesync.js` shows them from `openSite`. Pages that never call `openSite` (the piece demo, the home page) show nothing. Whether a page on a Claude artifact or a ChatGPT Site can fetch a file from its own build is untested, which is why the build line reads tags rather than fetching the stamp.

## Goals / Non-Goals

**Goals:**

- A reader on any stamped copy can reach the changelog by following a link, with no script and no fetch.
- One renderer for the build line, used by every page.

**Non-Goals:**

- A "new version available" notice, or any fetch of build metadata from the page.
- Proving that a live Claude artifact or ChatGPT Site serves the extra page. That stays an open item for a live trial.
- Changing either JSON file.

## Decisions

1. **The changelog page is rendered by `sitesync stamp`, in Rust.** It reuses the checked `Stamp` values and the standard library, escapes every value with one function, and is deterministic because every value comes from git. Rendering in `site:build` with shell would mean escaping in `sed`; rendering in the browser would need a fetch whose support on agent hosts is unknown. Every user of `sitesync stamp` gets the page, not only this repository's demos.
2. **The page is plain HTML with a strict policy.** `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">`, `<meta name="referrer" content="no-referrer">`, a small inline style and no script. Links go only to `REPOSITORY/commit/<sha>` and `REPOSITORY/pull/<n>`, built from the already checked repository address, and `./` back to the site.
3. **Each page names its changelog page in a tag.** `site:build` knows each page's depth, so it writes the relative path (`sitesync-changelog.html`, `../sitesync-changelog.html`, …). The module accepts only that exact shape, so a hostile tag can never become a `javascript:` or off-site link. Computing the path from `openSite`'s base was rejected because pages that open no site have no base.
4. **`showBuild(document)` is exported from `sitesync.js`.** `openSite` calls it; the piece demo calls it from `piece.js`, and the home page from a one-line module script. It adds the line once, so a page that calls both shows one line.
5. **`demo:deploy` passes `--stamp sitesync`.** `sitesync-live init` installs `sitesync` on `PATH`, and `docs/reconcile.md` already uses the same argument. The local deploy test records the stand-in `mise`'s arguments and checks for it; no live run.
6. **CI stamps every demo's three copies in a scratch repository.** `site:build-test` already builds a stamped chat copy in a repository of its own, because CI's checkout may lack the history `stamp` needs. It now copies every demo there, adds a nested page to one demo to exercise the relative path, and checks every stamped page's tags against the files in its build.

## Risks / Trade-offs

- [An agent host may not serve a second HTML page] → The version line still shows; the link may fail on that host. The docs and the pull request keep live reachability open.
- [A shallow checkout makes `demo:deploy` fail where it used to succeed] → The stamp's message says to fetch full history; `docs/make-your-own-copy.md` already asks for a full clone.
- [A build that copies a `sitesync-changelog.html` from the site's own files] → The stamp refuses it, as it refuses a planted JSON stamp.

## Migration Plan

None. Existing readers of the JSON files see no change. A page built before this change has no changelog tag and shows the line without a link.
