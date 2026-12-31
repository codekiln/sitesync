# Design

## Context

`sitesync stamp` already writes `sitesync-build.json` into each build, and `site:build --stamp` gives each page its label, commit and the path to `sitesync-changelog.html`. The build line reads those tags and fetches nothing. No page has been checked live on a Claude artifact or ChatGPT Site fetching a file from its own build (issue #203, "Release metadata, second slice").

## Goals / Non-Goals

**Goals:** tell a Pages reader that a newer build is published; never reload without the reader; keep the reader's unsent text.

**Non-Goals:** the notice on the Claude and ChatGPT copies; a change to the stamp's format; the app shell worker's own update path.

## Decisions

1. **Find the stamp beside the changelog page.** The page already names its path to `sitesync-changelog.html`, checked against a pattern of `../` segments, so replacing the file name gives a same-origin URL with no new tag. A page without the changelog tag stays inactive. Alternative: a new `sitesync-stamp` tag, which would change `site:build` for no gain.
2. **"Newer" means a different `source_commit`.** The page holds no time of its own build, and a rollback in git is a revert, a new commit. So any other commit is the build readers should get. Comparing `source_date_epoch` would need a new tag and would hide a host's restore of an older build.
3. **Active only when copy is `pages` and host is `static`.** Both tags must agree, so a Claude or ChatGPT build named `pages` by mistake stays inactive.
4. **One check at a time, at least 60 seconds apart, timed out after 10 seconds.** Focus and visibility events arrive together; the gap stops a burst of fetches from a reader switching tabs, including after a failure.
5. **Saves are functions the page registers.** `sitesync.js` held no draft save path, so the module adds `site.saveBeforeUpdate(save)` and `keepDraft(field, key)`, which keeps text in `sessionStorage`. Session storage lives as long as the tab and survives a reload, which is what the update needs; it keeps no text after the tab closes. A page with no save reloads directly.
6. **The browser check dispatches `focus`.** Headless Chrome gives a background tab no focus change to wait for, so the check dispatches the event the module listens to.

## Risks / Trade-offs

- [A page that lists `sitesync-build.json` in its app shell gets the cached stamp from the service worker] → no demo does; the fetch asks for no cache, and the shell's own update path covers those pages.
- [The notice is off on Claude and ChatGPT] → the docs say so, and the live check stays open in #203.
- [A save throws a host error the reader cannot act on] → the notice says the text could not be kept and asks the reader to copy it, and keeps the page.

## Migration Plan

None: a page gets the notice the next time it is built and published. Rolling back is a revert.
