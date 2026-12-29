# Tasks

## 1. Reconciler

- [x] 1.1 Print the deployed, queued and current copies on the run's last line in `docs/examples/reconcile.sh`; verified by `synthetic_a_queued_agent_copy_is_reported_apart_from_a_deploy`.
- [x] 1.2 Add `RECONCILE_ADDRESSES`, defaulting to `none` for a site with data and refusing `record` there; verified by `a_site_with_data_sends_github_no_address`, `a_site_with_data_refuses_to_send_its_address` and `a_private_copy_can_report_statuses_only`.

## 2. Synthetic check

- [x] 2.1 Run the script with `RECONCILE_DEPLOYMENTS=none` against the fake host and a data repository holding a private collection, and check that the build reads only the export; verified by `synthetic_a_build_reads_only_the_approved_export`.
- [x] 2.2 Check that a row merged alone publishes with the same stamp; verified by `synthetic_a_row_merged_alone_publishes_with_the_same_stamp`.
- [x] 2.3 Show that a build reading the private file and a script reporting a queued copy as deployed turn the check red; verified by `synthetic_a_build_that_reads_a_private_file_fails_the_check` and `synthetic_a_script_that_reports_a_queued_copy_as_deployed_fails_the_check`.

## 3. Documentation and CI

- [x] 3.1 Describe the summary line, `RECONCILE_ADDRESSES` and the synthetic tests in `docs/reconcile.md`; verified by `mise run docs:lint`.
- [x] 3.2 Run `mise run ci`, which runs the tests through `cargo test`.

## Workflow follow-up

- Archive this change after the pull request merges, as earlier reconciler changes were.
