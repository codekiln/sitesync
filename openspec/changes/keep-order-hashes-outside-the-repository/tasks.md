# Tasks

## 1. SDK

- [x] 1.1 Add `agent::locate_orders(xdg_state_home, home)` beside `adapter::locate`, returning `$XDG_STATE_HOME/sitesync/orders` for an absolute `XDG_STATE_HOME`, else `$HOME/.local/state/sitesync/orders`. Verify with unit tests for each case and for a relative `XDG_STATE_HOME`.
- [ ] 1.2 Make `write_order`, `read_order`, `order_site`, `load_order`, `save_result`, `resume` and `Loaded::finish` take the order-hash folder; write and read `<orders>/<id>`; run `check_trusted` on it with the site's working tree, refuse it inside the order's state folder, and require the hash file to be a regular file. Verify with `cargo test -p sitesync-sdk`.
- [ ] 1.3 Name the folder looked in, and the older-sitesync hint, in the missing-hash refusal. Verify with a test `order_from_older_sitesync_refused_with_run_again`.

## 2. CLI and live harness

- [ ] 2.1 In `crates/sitesync/src/main.rs`, resolve the folder with `locate_orders` from `XDG_STATE_HOME` and `HOME` and pass it to every order command; update `order`, `result` and `resume` help. Verify with `order_show_refuses_a_forged_order_with_its_hash_committed_in_the_site_folder` and `order_show_refuses_a_hash_folder_inside_the_checkout` in `crates/sitesync/tests/`, each checking that no tool call is printed and no adapter starts.
- [ ] 2.2 Pass the folder from `Env` in `crates/sitesync-live`. Verify with `cargo test -p sitesync-live`.

## 3. Skill and docs

- [ ] 3.1 Tell the agent in `.rulesync/skills/sitesync-agent-step/SKILL.md` to run sitesync without changing `HOME` or `XDG_STATE_HOME`, and to stop and show the person a missing-hash refusal; run `rulesync generate`. Verify with `rulesync generate --check`.
- [ ] 3.2 Update "A work order's hash" in `docs/security.md` and the work order layout in `docs/adapters.md` and `docs/architecture.md`. Verify with `rumdl check` and `mise run ci`.
- [ ] 3.3 Sync the delta spec into `openspec/specs/adapter-protocol/spec.md` and archive the change in the pull request that implements it.
