# Tasks

## 1. Adapter

- [x] 1.1 Accept `checkout_path` equal to the named `checkout` or `<checkout>/.sites-checkout` in `crates/sitesync-chatgpt/src/publish.rs`, checking digest and `HEAD` in that folder; verify with `cargo test -p sitesync-chatgpt`.
- [x] 1.2 Refuse a symbolic link at either folder, a path outside the named folder, and a `.sites-checkout-*` leftover, each with a test named for the attack; verify with `cargo test -p sitesync-chatgpt`.

## 2. Docs, skill and spec

- [x] 2.1 Update step 1 of "What a publish does" and the check paragraph in `docs/adapters.md`; verify with `rumdl check docs/adapters.md`.
- [x] 2.2 Update `.rulesync/skills/sitesync-agent-step/SKILL.md` and run `rulesync generate`; verify the generated copies match with `git diff`.
- [x] 2.3 Sync the delta into `openspec/specs/chatgpt-adapter/spec.md`; verify with `openspec validate --specs`.

## 3. Verification

- [x] 3.1 Run `mise run ci` and confirm it passes.
