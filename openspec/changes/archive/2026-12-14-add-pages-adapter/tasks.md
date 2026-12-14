# Tasks

## 1. Crate and configuration

- [x] 1.1 Add `crates/sitesync-pages` (library and binary) to the workspace and allow it in `mise run deps:check`
- [x] 1.2 Read and check the environment (decision 2), with tests for each refused value
- [x] 1.3 Answer `describe`, and read requests strictly
- [x] 1.4 `sitesync plan --copy COPY` in the SDK and CLI, with tests

## 2. Branch: status and publish

- [x] 2.1 Run `git` with argument lists, the fixed `-c` options and `GIT_TERMINAL_PROMPT=0`; create the work repository
- [x] 2.2 `ls-remote`, fetch, `ls-tree` and `cat-file --batch`; compute a site's digest on a commit (decisions 3 and 4)
- [x] 2.3 `status`, with tests for a missing branch, a missing marker, a bad marker, a link in the tree and a hand-edited file
- [x] 2.4 `publish` through a temporary index, `commit-tree` and a push without force, with the retry on a rejected push
- [x] 2.5 Root-site publish that keeps other sites' folders, and the refusals for a folder sitesync did not make and for name clashes

## 3. Pull

- [x] 3.1 The template subset reader, with tests for each refused construct
- [x] 3.2 Find the one template by its labels on the default branch
- [x] 3.3 Map an issue body to fields, with hostile tests: extra headings, a label not in the template, a multi-line input, a value outside a dropdown
- [x] 3.4 Read issue pages through `gh api` with a cursor; tests use a fake `gh` on `PATH`

## 4. End to end

- [x] 4.1 A test that runs `sitesync plan`, `apply` and a second `plan` against a local bare repository, and `pull` through a fake `gh`

## 5. Demo site and workflow

- [x] 5.1 `site/sitesync.json` for the home page, `site:build` and `dist/` in `.gitignore`; `site:check` checks the home site
- [x] 5.2 Add `site:` and `collection:` labels to each issue form, and create the labels in the repository
- [x] 5.3 Replace `.github/workflows/pages.yml` with the plan and apply workflow
- [x] 5.4 Update the home page's "What works today" and "Not built yet"

## 6. Docs

- [x] 6.1 `docs/adapters.md`: set up the Pages adapter
- [x] 6.2 `docs/make-your-own-copy.md`: publish your copy to Pages
- [x] 6.3 README rows; run the README assessment skills and resolve what they report

## Workflow follow-up

- After the merge, watch the first Pages run, switch the Pages source to `gh-pages`, check the four addresses, and run the workflow again to see an empty plan.
