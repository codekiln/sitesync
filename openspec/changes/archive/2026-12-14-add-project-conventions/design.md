## Context

The repository started empty. The design report it follows asks for zero crates in the core, a committed lock file, a pinned compiler, CI that checks the dependency tree, and actions pinned to commits.

## Goals / Non-Goals

**Goals:**

- Make the dependency rule and the unsafe-code rule fail a pull request, not wait for a reviewer to notice.
- Keep private names out of a public repository with a check that does not itself list them.
- Give every coding agent the same instructions from one source.

**Non-Goals:**

- Release tooling. It has its own issue.
- Checking text that never passes through a commit, such as issue and pull request bodies. That stays the author's job.

## Decisions

- **The dependency check compares package names, not counts.** `cargo metadata --locked` lists every package in the resolved tree, so a name list catches a swapped crate as well as an added one. The allowed list lives in the task file, so the pull request that adds a crate shows the change.
- **The identity scan runs only where the maintainer's own task is installed.** Its patterns live outside the repository, because a list of names to block would publish those names. Contributors without the task skip the hook; CI cannot run it.
- **Rust comes from `rust-toolchain.toml`, other tools from mise.** rustup reads the toolchain file with no extra setup, which follows Prefer Standards and Defaults. CI installs the toolchain once before the checks run in parallel.
- **`CLAUDE.md` is the one line `@AGENTS.md`, written by hand.** Rulesync writes `AGENTS.md` for Codex; generating Claude Code's rules too would give the two clients two copies to drift apart.

## Risks / Trade-offs

- [The identity scan is local only] → The agent instructions say what may never be written, and review catches what the hook cannot see.
- [Vendored OpenSpec skills are not linted] → They are kept as OpenSpec ships them so an upgrade replaces them whole.
