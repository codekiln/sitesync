# Tasks

## 1. The piece's binary files

- [x] 1.1 Write `.mise/lib/piece-assets.mjs` and the `site:piece-assets` task that write `site/piece/assets/boat.png`, `chime.wav` and `knock.wav`, and with `--check` fail naming any committed file that differs; verify `mise run site:piece-assets -- --check` passes and fails after one byte of a WAV changes
- [x] 1.2 Add `site:piece-assets --check` to `mise run ci` and verify `mise run ci` lists it

## 2. The demo

- [x] 2.1 Write `site/piece/lock.js`, the lock's rules with no DOM, and `tests/js/piece-lock.test.mjs`; verify `mise run js:test` passes
- [x] 2.2 Write `site/piece/index.html`, `piece.css`, `piece.js`, `sound.js` and `sitesync.json` (no collections); verify `mise run site:check` passes and the piece plays by keyboard and buttons in a browser from `site/piece/dist/pages/`
- [x] 2.3 List the demo on the home page, in `README.md` and in `docs/architecture.md`; verify the home build links to `piece/`

## 3. The check of every copy

- [x] 3.1 Write `tests/browser/piece.mjs` and the `browser:piece` task: build the three copies, run `sitesync check --adapters` with the three adapters' `describe`, compare files, serve each build as its host does and play the piece; verify `mise run browser:piece` passes
- [x] 3.2 In the same test, build a copy without `lock.js` and verify the check reports that file
- [x] 3.3 Add `browser:piece` to `mise run ci` and add the piece's files to the Pages workflow's address check; verify `mise run ci` passes
- [x] 3.4 Add to `docs/static-sites.md` which of the piece's file types each host serves and how the check emulates each host, with the sources in the repository; verify `mise run docs:lint` passes

## Workflow follow-up

- Sync the delta into `openspec/specs/demo-deploy/spec.md` and archive the change after the pull request merges.
