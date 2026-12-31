# Proposal

## Why

A reader who keeps a demo open after a merge keeps reading the old build, with no sign that a newer one is published. Issue #203's second release-metadata slice asks for a "new version available" notice that never reloads by itself and keeps the reader's unsent text first. Only the GitHub Pages copy has shown that a page can fetch a file from its own build, so the notice starts there.

## What Changes

- On the GitHub Pages copy, a page that opens its site fetches its build's `sitesync-build.json` when it becomes visible or gains focus, at most once a minute, and shows a notice when the stamp names another commit than the page's.
- The notice offers "Update now" and "Not now". "Update now" runs the page's save functions, then reloads; a failed save keeps the page and says so. The page never reloads by itself.
- A stamp that cannot be fetched or read is ignored, with no notice, no message and no retry. Every value from the stamp is shown as text.
- The Claude artifact and ChatGPT Site copies fetch nothing and show no notice until a live check shows a page there can fetch a file from its own build.
- `site/shared/sitesync.js` gains `site.saveBeforeUpdate(save)` and `keepDraft(field, key)`, which keeps a field's text in the tab's session storage across the reload. The chat demo keeps its composer's draft this way.
- `mise run browser:update`, part of `mise run ci`, checks the notice in headless Chrome against two stamped builds of the chat demo.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `build-stamp`: a stamped Pages page may now fetch its own stamp to offer a newer build; the build line itself still fetches nothing.

## Impact

- `site/shared/sitesync.js`, `site/shared/site.css`, `site/chat/chat.js`.
- `tests/js/update-notice.test.mjs`, `tests/js/stand-ins.mjs`, `tests/browser/update.mjs`, `.mise/tasks/browser/update`, `.mise/tasks/ci`.
- `docs/static-sites.md`, `docs/architecture.md`.
- No change to the SDK, the CLI, the stamp's format or row merging.
