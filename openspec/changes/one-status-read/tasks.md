# Tasks

## 1. Protocol

- [x] 1.1 Parse an optional boolean `checks_from` in a `describe` answer into `Describe`, refuse any other value, and verify with a test named for a malformed `checks_from` in `crates/sitesync-sdk/tests/protocol.rs`.
- [x] 1.2 Describe `checks_from` and its promise in `docs/adapters.md`, and verify with `rumdl check docs/adapters.md`.

## 2. Apply

- [x] 2.1 In `apply`, start a `publish` step at the publish phase when the adapter says `checks_from: true` and the step is not a restart, and verify the existing `apply` tests in `crates/sitesync/tests/adapters.rs` still pass.
- [x] 2.2 Keep the status read for a step that `resume` restarts after a write call with no saved result, and verify with a test that a restarted step through a `checks_from` adapter asks for `status` first.
- [x] 2.3 Add a core test with the fake adapter that a `checks_from` adapter gets no `status` before its `publish`, and that an adapter without the key still does.
- [x] 2.4 Update the plan-and-apply flow in `docs/architecture.md`, and verify with `rumdl check`.
- [x] 2.5 Skip the read only for a step with no pending request, and verify with a test that a restart whose `status` needs the agent resumes with that `status` request.
- [x] 2.6 Record `delegated` in a publish order's progress and refuse its resume when the adapter no longer says `checks_from`, and verify with a test named for it.

## 3. Adapters

- [x] 3.1 The ChatGPT adapter says `checks_from: true` and writes nothing when the Site already shows `digest`; verify with an end-to-end test that a publish reads the Site once before its first write and that a Site changed after the plan is still refused with no write call.
- [x] 3.2 The Claude adapter says `checks_from: true` and writes nothing when the artifact already shows `digest`; verify with an end-to-end test that a publish reads the artifact once before its first write and that an artifact changed after the plan is still refused.
- [x] 3.3 Verify that applying the same plan twice through each adapter publishes nothing the second time.

## 4. Integration

- [x] 4.1 Run `mise run ci` and verify it passes.
