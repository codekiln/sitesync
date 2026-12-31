# Tasks

## 1. Builds that fit each host

- [x] 1.1 `site:build` writes the home link per copy; verified by the `site:build-test` cases for Claude, ChatGPT, Pages and a user site
- [x] 1.2 `site:build --copy claude` renames `data/*.jsonl` and `ai/*.md` to `.txt` names and adds the `sitesync-text-suffix` tag; verified by `site:build-test`
- [x] 1.3 `site/shared/sitesync.js` reads the suffix tag; verified by three `tests/js/sitesync.test.mjs` cases, including a hostile value
- [x] 1.4 Describe the per-copy build in `docs/static-sites.md`; verified by `mise run docs:lint`

## 2. CI check

- [x] 2.1 Add `mise run site:fit` and make `ci` depend on it; verified to fail on five demos with the old build script and pass with the new one
- [x] 2.2 `mise run ci` passes locally and on GitHub

## Workflow follow-up

- Sync the delta into `openspec/specs/demo-deploy/spec.md` and archive the change after merge.
