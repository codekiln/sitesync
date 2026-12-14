## 1. Workspace

- [x] 1.1 Add the SDK and CLI crates with forbidden unsafe code; verify with `cargo build --locked`

## 2. Checks

- [x] 2.1 Add the mise tasks and the CI workflow; verify with a passing CI run on a pull request
- [x] 2.2 Add the dependency check; verify it fails when a crate is added
- [x] 2.3 Add the identity scan hooks; verify a commit runs them

## 3. Agent instructions

- [x] 3.1 Generate `AGENTS.md` and the skills with Rulesync; verify with `mise run rulesync:check`
