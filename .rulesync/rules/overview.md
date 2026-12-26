---
root: true
targets: ["*"]
description: "codekiln/sitesync project instructions"
---

# sitesync

sitesync publishes one web application to several hosts (GitHub Pages, Claude artifacts, ChatGPT Sites), keeps readers' data in git as the record, and brings rows that readers write on a host back into git. The design is the report [A Rust CLI to publish and sync database-backed sites](https://codekiln.github.io/logseq-encode-garden/ChatGPT/Sites/Report/26/12/A-Rust-CLI-to-Publish-and-Sync-Database-Backed-Sites-Across-ChatGPT-Sites-Claude-Artifacts-and-GitHub-Pages/). Read its Invariants, Core model and Threat model sections before changing the SDK.

## Layout

`docs/architecture.md` maps the crates and library modules and how each command flows through them; read it before changing the SDK.

- `crates/sitesync-sdk`: the library: manifest types, check, merge, plan and apply, and the adapter protocol.
- `crates/sitesync`: the CLI. It parses arguments, calls the SDK and prints. Keep logic out of it.
- `crates/sitesync-pages`: the GitHub Pages adapter, a separate program that runs `git` and `gh`. The SDK's no-network rule does not apply to it; its own rules are in `docs/adapters.md`.
- `crates/sitesync-claude`: the Claude artifact adapter, a separate program that answers every request with operations an agent makes with Claude Code's built-in Artifact tools or the claude-artifacts connector, and parses the saved results; it opens no network connection. Its rules are in `docs/adapters.md` and `openspec/specs/claude-adapter`.
- `crates/sitesync-chatgpt`: the ChatGPT Sites adapter, a separate program that answers every request with Sites plugin tool calls for a Codex session and parses the saved results; it opens no network connection. Its rules are in `docs/adapters.md` and `openspec/specs/chatgpt-adapter`.
- `crates/sitesync-s3`: `sitesync-s3`, a store program that keeps a site's uploads in one bucket of an S3-compatible object store. It runs `curl` with the key on standard input and reads its settings from its environment; its guide is `docs/media-store.md` and its rules are in the `s3-store` spec of `openspec/changes/add-data-repository-and-media-store`.
- `crates/sitesync-agent-step`: the library both agent-step adapters use to read requests, walk rounds and find the JSON in a saved result.
- `crates/sitesync-live`: `sitesync-live`, behind `mise run adapters:init`, `demo:deploy`, `live:test` and `live:teardown`. It may run `git`, `gh`, `cargo` and `mise` and read the clock, but uses no third-party crate; `testsite/` is the site the live test publishes. Its guide is `docs/make-your-own-copy.md`.
- `site/`: the demo site published to GitHub Pages by `sitesync apply`; one folder per demo, each a sitesync site with `sitesync.json` and `data/`, and the home page, a site of its own. `mise run site:build` writes each site's `dist/pages/`.
- `docs/`: plain Markdown documentation.
- `openspec/`: specs and changes.

## Rules for code

- The SDK and the CLI use the Rust standard library alone. `mise run deps:check` fails when `cargo metadata` lists any other package. A crate needs a written reason in the pull request and in a comment above it in `Cargo.toml`.
- Every crate forbids unsafe code. No build scripts and no procedural macros.
- The core opens no network connection, reads no environment variable that carries a credential, and never reads the clock.
- Treat every row, manifest and adapter answer as hostile input. Add a test named for the attack when you add a refusal.
- A change to row merging (`crates/sitesync-sdk/src/merge.rs`, or how `pull` calls it) names the requirement in `openspec/specs/row-merge/spec.md` it affects, and runs `cargo test -p sitesync-sdk --test merge` along with `mise run ci`. A pull from one host must leave rows written in git and every other host's rows unchanged.

## Public repository

This repository is public. Write only about the project and made-up sample data. Never name an employer, a client, a private repository, a private site, or a person other than the maintainer's public handle, in code, docs, issues, pull requests, commits or branch names. The lefthook pre-commit and commit-msg hooks run the maintainer's identity scan where it is installed; a hook failure means the text must change, never that the hook should be skipped.

Live runs against real accounts happen outside this repository: `sitesync-live` keeps every record, work order, result and report under `~/.local/state/sitesync`, and no `live:`, `demo:` or `adapters:` task may run in CI. When an agent carries out a sitesync work order, load the `sitesync-agent-step` skill first. A tool result enters the repository only through `mise run fixtures:redact`, which replaces real ids with fake ones. Use obviously fake ids in tests and docs. The `live-ids` hooks and `mise run live-ids:scan` stop real ids; `docs/security.md` explains them.

## Workflow

- Work from a GitHub issue. Use one worktree per issue under `.worktrees/<number>-<slug>`, on a branch of the same name.
- Commit messages follow Conventional Commits with a gitmoji, and end with a line naming the issue: `#<number> <issue title>`.
- Run `mise run ci` before pushing. Merge with a squash merge after CI passes.
- Issues labeled `sitesync row` are reader rows sent through the demo site's issue forms, not work items.

## OpenSpec

Use OpenSpec for planned features and conventions. Load the matching OpenSpec skill before creating or editing an artifact, and follow the instructions the OpenSpec CLI returns.

## Writing

Before writing or revising documentation or other project prose, read `.rulesync/rules/communication-style.md`. After changing `README.md`, run the `assess-readme-style` and `assess-readme-purpose` skills and resolve what they report.

## Generated files

`AGENTS.md`, `CLAUDE.md`, `.claude/skills/` and `.agents/skills/` are generated from `.rulesync/` by `rulesync generate`. Edit the sources, regenerate, and commit sources and outputs together.
