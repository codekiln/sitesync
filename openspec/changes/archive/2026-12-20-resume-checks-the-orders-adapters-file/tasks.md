# Tasks

## 1. Work order

- [x] 1.1 Add `adapters` to `Order` in `crates/sitesync-sdk/src/agent.rs`, written from `Adapters.path` and `null` for harness orders, refuse a non-UTF-8 path at write time, require a string exactly when `command` is not `harness` in `from_value`, and raise `ORDER_VERSION` to 3. Verify with tests `order_v2_refused_with_run_again` and `harness_order_with_adapters_refused` in `cargo test -p sitesync-sdk`.
- [x] 1.2 In `agent::resume`, refuse an order whose `adapters` is not `ctx.adapters.path` before any entry lookup or program start, naming both files. Verify with `forged_order_names_other_adapters_file` and `resume_refuses_adapters_flag_naming_another_file` in `crates/sitesync/tests/`, each checking that no adapter started.
- [x] 1.3 Print `adapters` in `sitesync order show`. Verify with the existing `order show` test extended.

## 2. CLI and live harness

- [x] 2.1 Make the exit-4 line `{"order":"…","adapters":"…"}` in `crates/sitesync/src/main.rs`, and update `resume` help. Verify with `resume_with_exit_line_adapters_ignores_xdg_config_home`: a plan with `--adapters` stops, `resume --adapters` with another `XDG_CONFIG_HOME` finishes, and `resume` without the flag exits 2.
- [x] 2.2 Check that `sitesync-live resume` refuses an order whose adapters file differs from its run's, for `live:test` and `demo:deploy`. Verify with a test in `crates/sitesync-live/tests/` that reports the run stopped and starts no adapter.

## 3. Skill and docs

- [x] 3.1 Update `.rulesync/skills/sitesync-agent-step/SKILL.md` to pass the exit line's `adapters` to `resume --adapters`, and to stop and show the person a refusal when it has no exit line; run `rulesync generate`. Verify with `rulesync generate --check`.
- [x] 3.2 Update "The agent step" in `docs/adapters.md` (exit line, `order show` fields, the refusal) and say in `docs/security.md` that the order hash shows a change but not who wrote the order. Verify with `rumdl check` and `mise run ci`.
- [x] 3.3 File an issue for keeping the order hash outside the repository, so a forged order cannot reach `order show`: [#166 Keep each work order's hash outside the repository](https://github.com/codekiln/sitesync/issues/166). Verify by linking it from the pull request.

## Workflow follow-up

- Sync the delta spec into `openspec/specs/adapter-protocol/spec.md` and archive the change in its own pull request.
