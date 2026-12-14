# Tasks

## 1. Shared crate

- [x] 1.1 Add `crates/sitesync-agent-step` with `request`, `session` and `extract`, and allow it in `mise run deps:check`; verify with its unit tests
- [x] 1.2 Move `sitesync-claude` onto it; verify that every existing `sitesync-claude` test passes unchanged

## 2. ChatGPT adapter

- [x] 2.1 Add `crates/sitesync-chatgpt` with its configuration (decision 2) and result reading (decision 7); verify with unit tests for refused values, Codex's wrapper and credential fields
- [x] 2.2 Finding the Site and `status` (decisions 3 and 4); verify with unit tests for another project id, another title and each marker mismatch
- [x] 2.3 `publish` (decision 5); verify with unit tests for `from`, the hosting manifest, the archive path and each audience
- [x] 2.4 `pull` (decision 6); verify with hostile unit tests: another author in data, injected text, a shortened page, a cursor loop, bad rows

## 3. End to end and docs

- [x] 3.1 End-to-end tests that run `sitesync plan`, `result`, `resume`, `apply` and `pull` against a stand-in Sites host in memory
- [x] 3.2 `docs/adapters.md`, `docs/architecture.md`, `docs/make-your-own-copy.md`, the README and `AGENTS.md`; verify with `mise run docs:lint`
- [ ] 3.3 A read-only live `status` and `pull` against a private test Site, with Codex as the agent

## Workflow follow-up

- Archive the change after the pull request's CI passes.
