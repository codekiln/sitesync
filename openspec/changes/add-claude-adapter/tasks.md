# Tasks

## 1. Crate and configuration

- [x] 1.1 Add `crates/sitesync-claude` (library and binary) to the workspace and allow it in `mise run deps:check`
- [x] 1.2 Read and check the environment (decision 2), with tests for refused values
- [x] 1.3 Answer `describe`, and read requests and rounds strictly

## 2. Reading results

- [x] 2.1 Find the JSON object in a saved result; size limits per tool; failed calls
- [x] 2.2 Read a `db_list` result: summary, tag, document lines and count

## 3. Status and publish

- [x] 3.1 Find the artifact: record, configured slug, or `list_artifacts` pages by title
- [x] 3.2 `status` from `get_artifact` and `list_files`, with tests for another slug, differing versions, a file from elsewhere, a missing hash
- [x] 3.3 `publish`: check the stage, compare with `from`, `publish_files`, and `declare_capabilities` on create

## 4. Pull

- [x] 4.1 Map reader documents to rows with the cursor, with hostile tests: a row in another reader's document, injected instructions, a large document, bad ids

## 5. End to end and docs

- [x] 5.1 Tests that run `sitesync plan`, `result`, `resume`, `apply` and `pull` with recorded results
- [x] 5.2 `docs/adapters.md`, `docs/architecture.md`, the README and `AGENTS.md`
- [x] 5.3 A live run against a private test artifact
