# Tasks

## 1. Browser module

- [x] 1.1 Add the update watch to `openSite` in `site/shared/sitesync.js`, active only on a stamped Pages page; verify with `node --test tests/js/update-notice.test.mjs` (unchanged, newer, invalid, unavailable, inactive on claude and chatgpt).
- [x] 1.2 Add the notice with "Update now" and "Not now", `site.saveBeforeUpdate` and `keepDraft`; verify the no-automatic-reload, save-then-reload and failed-save tests pass.
- [x] 1.3 Style the notice in `site/shared/site.css` and keep the chat demo's composer draft with `keepDraft`.

## 2. Checks and docs

- [x] 2.1 Add `tests/browser/update.mjs` and `mise run browser:update`, and add it to `mise run ci`; verify it passes on two stamped chat builds.
- [x] 2.2 Document the notice in `docs/static-sites.md` and `docs/architecture.md`, including that the agent-host copies stay inactive until a live check; verify with `mise run docs:lint`.
- [x] 2.3 Run `mise run ci` and `openspec validate add-update-notice --strict`.

## Workflow follow-up

- Archive this change in a follow-up pull request after the merge.
- The live check that a Claude artifact and a ChatGPT Site page can fetch a file from its own build stays open in #203.
