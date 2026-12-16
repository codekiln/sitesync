# Tasks

## 1. Workflow mode configuration

- [x] 1.1 In `crates/sitesync-pages/src/config.rs`, read `SITESYNC_PAGES_MODE`, `SITESYNC_PAGES_WORKFLOW` and `SITESYNC_PAGES_WAIT`, and have `describe` refuse bad values; verify with tests named `an_unknown_mode_is_refused`, `workflow_mode_without_a_workflow_is_refused`, `a_workflow_path_is_refused`, `a_wait_out_of_bounds_is_refused` and `a_branch_setting_in_workflow_mode_is_refused`, and that an unset mode leaves every branch-mode test passing unchanged.
- [x] 1.2 Give workflow mode the host id `<owner>:<repo>:workflow:<site>` and keep the branch-mode address rules; verify with a test.

## 2. The digests command

- [x] 2.1 Add `sitesync-pages digests <site>=<folder> …` in `main.rs`, using `sitesync_sdk::digest::digest_folder` and refusing a site name the manifest would refuse; verify that its digest equals `plan`'s for the same folder, with a test named `a_digests_site_name_with_a_slash_is_refused`.
- [x] 2.2 Read a downloaded `sitesync-digests.json` file with the strict JSON reader, at most 64 KiB; verify with tests named `a_digests_file_with_a_duplicate_key_is_refused`, `a_digests_file_with_a_bad_digest_is_refused` and `an_oversized_digests_file_is_refused`.

## 3. Status from the served run

- [x] 3.1 Refuse a repository whose Pages `build_type` is not `workflow`, and one whose `github-pages` environment lets another branch deploy; answer `live: null` when Pages is off; verify with tests named `a_branch_deployed_repository_in_workflow_mode_is_refused` and `an_environment_open_to_any_branch_is_refused`, using a stand-in `gh`.
- [x] 3.2 Find the served deployment among the 30 newest; verify with stand-in answers that a running newer deployment leaves the older `success` one served, that no deployment gives `live: null`, and that deployments without a success give a digest no build has.
- [x] 3.3 Apply the deployment and run checks; verify with tests named `a_deployment_made_by_hand_is_not_trusted`, `a_success_status_added_by_hand_is_not_trusted`, `a_run_of_another_workflow_is_not_trusted`, `a_run_from_another_branch_is_not_trusted`, `a_run_for_another_sha_is_not_trusted`, `a_log_url_on_another_host_is_not_trusted`, `a_run_id_with_letters_is_not_trusted`, `a_short_sha_is_not_trusted` and `a_deployment_pages_did_not_finish_is_not_trusted`.
- [x] 3.4 Answer the served run's digest for the site, `live: null` when it has none, and unknown with a note when the artifact has expired; cache a run's checks and digests by run id; verify each with a stand-in `gh`.

## 4. Publish as a bounded wait

- [x] 4.1 Check `dir` against `digest` as in branch mode; verify that the stand-in `git` receives no `push` and the stand-in `gh` no dispatch, in a test named `workflow_mode_publish_pushes_and_dispatches_nothing`.
- [x] 4.2 Poll every 15 seconds up to the wait, answering `ok:true` when the served digest equals `digest` and `ok:false` on timeout; verify with an injected clock and sleep, including the already-deployed case.
- [x] 4.3 Stop early on a foreign served digest, a failed tip run with no rerun pending, and a served tip run with another digest; verify with tests named `a_deployment_after_the_plan_stops_publish`, `a_failed_run_stops_publish` and `a_different_workflow_build_stops_publish`.
- [x] 4.4 Wait out `Retry-After` on a `403` or `429` within the wait; verify with a stand-in `gh`.

## 5. Documentation and an end-to-end check

- [x] 5.1 Add "Pages deployed by a workflow" to `docs/adapters.md`: the settings, the two workflow steps with an example, the environment policy, `--adapter-timeout` for a long wait, who approves a publish, and the trust claim; verify `rumdl check` passes.
- [x] 5.2 Add a `plan` and `apply` test in `crates/sitesync/tests` with a stand-in `gh`: `plan` lists a publish, `apply` waits for the deployment and writes the record, and a second `plan` after the record commit exits 0 with `--detailed-exitcode`.
- [x] 5.3 Run `mise run ci` and verify it passes.

## Workflow follow-up

- [x] Run a live `plan` and `apply` against a repository that deploys Pages from a workflow, outside this repository, and note the result on issue #70.
- [x] Archive the change after the pull request is merged.
