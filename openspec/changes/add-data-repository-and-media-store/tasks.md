# Tasks

Each refusal gets a test named for the attack, as AGENTS.md asks; the names below are the ones to use. Every test uses the fake adapter, a fake store, a stand-in for `curl` and made-up names. No task creates a bucket or a key or runs against a real one.

## 1. The data root

- [x] 1.1 Parse `data` in `manifest.rs` as an object with only `id`, 16 to 64 lowercase letters and digits; verify with `data_id_naming_a_repository_is_refused` and `data_with_an_address_key_is_refused`.
- [x] 1.2 Add an SDK module for the data root: accept `--data DIR` only when absolute, free of symbolic links, in a git working tree, outside the site's working tree and writable only by its owner; read `sitesync-data.json` with exactly `v`, `id` and `schema`; refuse another id; verify with `data_root_inside_the_app_checkout_is_refused`, `data_root_behind_a_symlink_is_refused`, `data_root_writable_by_another_user_is_refused`, `data_marker_with_extra_key_is_refused`, `data_marker_that_is_a_symlink_is_refused` and `data_root_of_another_site_is_refused`.
- [x] 1.3 Add `--data` and `--data-default-branch` to `check`, `pull`, `plan` and `apply` in `main.rs`; refuse a site with `data` and no `--data`, and `--data` for a site without `data`; read and write rows only in `DIR/data/`; make `check` report `SITE/data/`; verify with `pull_without_data_root_starts_no_adapter`, `rows_left_beside_the_code_are_reported` and `pull_changes_only_the_data_checkout`.
- [x] 1.4 Require `--state` for a site with `data` and refuse a state folder inside the data checkout; verify with `pull_with_data_and_no_state_is_refused` and `state_folder_inside_the_data_checkout_is_refused`.
- [x] 1.5 Apply the default-branch refusal of `pull` to the checkout that holds the rows; this changes the requirement "Pull refuses the default branch" in `openspec/specs/row-merge/spec.md`, so run `cargo test -p sitesync-sdk --test merge`; verify with `pull_on_the_data_default_branch_is_refused` and `pull_with_the_app_on_its_default_branch_runs`.
- [x] 1.6 Show that rows moved unchanged into a data root pass `check` and that the next pull writes nothing; verify with `moved_rows_keep_their_ids`.

## 2. Private rows in output

- [x] 2.1 For a site with `data`, print counts per collection and rule in `check`, `pull`, `plan`, `apply` and `resume`; add `--show-ids` and `--show-rows`; change `print_pull`, `print_adapter_pull` and `print_restore_plan` in `crates/sitesync/src/main.rs`; verify with `skipped_row_prints_no_id_or_text`, `reader_chosen_id_is_not_printed`, `restore_plan_prints_counts_only`, `show_ids_prints_ids_and_no_values` and `show_rows_prints_the_plan_rows`.
- [x] 2.2 For a site with `data`, save an adapter's or store program's standard error and `error` text under the state folder and print only the program's role, the request, how it failed and the file's path; verify with `adapter_error_holding_a_row_is_not_printed` and `store_stderr_is_saved_not_printed`.
- [x] 2.3 Keep the output of a site without `data` as it is; verify the existing output tests pass unchanged.

## 3. Published collections and the export

- [x] 3.1 Parse `publish` on a collection, false when absent, and refuse it in a site without `data`; verify with `publish_without_data_is_refused`.
- [x] 3.2 Add `sitesync export`: write `<state>/export/data/<collection>.jsonl` for published collections without tombstones and `<state>/export/files/` with the uploads those rows name from the verified media folder, replacing an earlier export; exit 1 naming a missing upload; verify with `export_holds_no_private_collection`, `export_leaves_out_a_photo_only_private_rows_name`, `export_leaves_out_tombstones`, `collection_made_private_leaves_the_export` and `export_names_a_missing_upload`.
- [x] 3.3 Make `plan` compute the export from the data commit and refuse a missing or different `<state>/export/`, and make `apply` repeat the check; verify with `plan_refuses_a_stale_export` and `apply_refuses_an_export_changed_after_the_plan`.
- [x] 3.4 Make `mise run site:build` read rows and uploads only from the export folder for a site with `data`, and fail without one; verify with a build test, `build_with_data_root_present_holds_no_private_row`, that runs the build while the data root holds a private collection.

## 4. Tombstones

- [x] 4.1 Accept a tombstone line in `merge.rs` and `site.rs`: exactly `id`, `host`, `host_id` and `"removed": true`; make `check` report one with another key or sharing its id with a row; verify with `tombstone_with_a_field_is_reported` and `tombstone_and_row_with_one_id_are_reported`.
- [x] 4.2 Make `pull`, through an adapter and from a rows file, keep every tombstone and leave out a row whose id has one, for `append` and `state` collections, and count the rows left out; name the requirement "A tombstoned row never comes back" and run `cargo test -p sitesync-sdk --test merge`; verify with `host_row_with_a_tombstone_is_not_added`, `state_read_keeps_the_tombstone`, `rows_file_cannot_bring_back_a_removed_row` and `pull_twice_keeps_the_tombstone`.
- [x] 4.3 Make the restore planner in `restore.rs` plan no tombstoned row and count a host row with a tombstone as held; verify with `restore_never_sends_a_removed_row` and `tombstone_does_not_stop_the_restore_of_other_rows`.
- [x] 4.4 Show that an incomplete read removes nothing; verify with `incomplete_state_read_removes_no_row`.

## 5. Both checkouts in plans and work orders

- [x] 5.1 Record `data_commit` in the plan, refuse a `plan` with the data checkout off its default branch or with changes, and add `data_commit` to `record.rs` for a site with `data` only; verify with `plan_from_a_pull_branch_is_refused`, `record_of_a_site_with_data_holds_data_commit` and `data_commit_in_a_site_without_data_is_reported`.
- [x] 5.2 Make `apply` refuse a data checkout at another commit, with changes or off its default branch; verify with `apply_refuses_rows_merged_after_the_plan` and `apply_refuses_uncommitted_rows`.
- [x] 5.3 Record the data root, the data checkout's branch and commit and the site's commit in a work order in `agent.rs`, inside its hash; make `resume` refuse a change in any of them; verify with `resume_refuses_a_moved_data_checkout`, `resume_refuses_a_moved_app_checkout` and `resume_needs_no_data_flag`.
- [x] 5.4 In `pull`, refuse uncommitted changes to a rows file it would write unless given `--allow-dirty`; note each rows file's hash when read; before writing, check the data checkout's branch and commit and each file's hash; verify with `pull_refuses_uncommitted_rows`, `second_writer_between_read_and_write_is_detected` and `branch_switched_during_pull_is_detected`.

## 6. Schema numbers and migrations

- [x] 6.1 Parse `schema` in the manifest and read the stored number from `sitesync-data.json`; refuse `check`, `pull`, `plan` and `apply` when they differ, saying which is behind; verify with `rows_behind_the_manifest_are_refused`, `manifest_behind_the_rows_is_refused` and `schema_zero_is_refused`.
- [x] 6.2 Add to `git.rs` reading a file at a commit, with an argument list and a cleared environment, refusing a `REV` that starts with `-`; verify with `rev_shaped_like_an_option_is_refused`.
- [x] 6.3 Add `check --migrated-from REV` with `--retire COLLECTION.FIELD` and `--allow-removal`: report a schema step other than one, a missing row, an added row or tombstone, a missing tombstone, a changed identity key and an unnamed retired field, and print the count for each retired field; verify with `migration_raising_schema_by_two_is_reported`, `row_lost_by_a_migration_is_reported`, `changed_id_is_reported_as_missing_and_added`, `tombstone_lost_by_a_migration_is_reported_even_with_allow_removal`, `field_dropped_without_retire_is_reported`, `renamed_field_passes_with_retire` and `migration_check_writes_nothing`.
- [x] 6.4 Accept `row_schema` in `describe` and `schema` on a pull row in `protocol.rs`; refuse `schema` from an adapter that did not describe it; verify with `row_schema_that_is_text_is_refused` and `schema_from_an_adapter_without_row_schema_is_refused`.
- [x] 6.5 In `pull`, leave whole a row whose schema differs from the manifest's, at every schema number: keep an `append` row git holds, skip any other and count it, keep git's `state` row; name the requirement "A row from another schema is left whole" and run `cargo test -p sitesync-sdk --test merge`; verify with `old_schema_state_row_keeps_git_row`, `old_schema_new_row_is_skipped_whole`, `future_schema_row_at_schema_1_is_skipped`, `row_without_schema_is_schema_1` and `skipped_row_comes_in_through_a_rows_file`.
- [x] 6.6 Refuse, once `schema` is above 1, a copy with `write` or `form` access whose adapter lacks `row_schema`; verify with `adapter_without_row_schema_is_refused_above_schema_1`.
- [x] 6.7 Store the manifest's `schema` with each row in `site/shared/sitesync.js`, and report it from the Claude adapter (the reader's document), the ChatGPT adapter (a `schema` column of the rows table, documented in `docs/adapters.md`) and the Pages adapter (one `schema:<N>` label); verify with a JS test `written_row_carries_the_schema` and adapter tests `row_schema_is_read_from_the_document`, `table_without_schema_column_sends_none` and `issue_with_two_schema_labels_sends_none`.

## 7. The `media` key, the `file` type and store programs

- [x] 7.1 Parse `media` with only `store`; add `Type::File { types, max_bytes }` with the four types and the 1 GiB cap, refused without `media`, in a `reach: host` collection and through a form; verify with `media_with_a_bucket_key_is_refused`, `file_field_without_media_is_refused`, `file_type_outside_the_list_is_refused` and `file_field_through_a_form_is_refused`.
- [x] 7.2 In `files.rs`, recognize PDF, MP3, MP4 and WAV by leading signature, refuse the four image signatures for a `file` field, and hash a file while reading it; verify with `html_named_as_pdf_is_refused`, `photo_sent_to_a_file_field_is_refused`, `pdf_reported_as_png_gets_pdf` and a known-answer test of the streaming hash.
- [x] 7.3 Make a site with `media` write nothing to `data/files/` and make `check` report every entry there; verify with `store_site_writes_no_file_to_git` and `photo_committed_by_hand_in_a_store_site_is_reported`.
- [x] 7.4 Accept `stores` in the adapters file in `adapter.rs` with the adapter rules and the `<site>#<store>` override; refuse an `env` name containing `KEY`, `SECRET`, `TOKEN` or `PASSWORD`; exit 2 before any program for a missing store; make `check --adapters` report it; verify with `store_program_in_the_repository_is_refused`, `store_env_holding_a_key_is_refused`, `missing_store_starts_no_program` and `store_environment_is_cleared`.
- [x] 7.5 Add the store requests to a new SDK module with the strict answer checks: `describe`, `stat`, `list`, `put`, `get`; refuse `needs`, an unknown key, a name outside the form, a name not asked for, a repeated cursor and a wrong `stored` count; verify with `store_answer_with_a_signed_link_is_refused`, `store_asking_for_an_agent_is_refused`, `store_object_named_like_a_path_is_refused`, `stat_name_not_asked_for_is_refused`, `store_list_cursor_loop_is_refused` and `store_for_another_version_is_refused`.
- [x] 7.6 Create the `put` and `get` folders under the state folder; after a `get`, refuse a symbolic link, a non-regular entry and an unrequested name, and accept a file only by its hash and its type's rules; verify with `symlink_in_the_get_folder_is_refused`, `unrequested_file_in_the_get_folder_is_refused`, `same_size_other_content_is_refused` and `svg_stored_as_png_is_refused`.
- [x] 7.7 Add `sitesync-fake-store` beside the fake adapter, driven by a script file, able to hold objects, lose them, and return other content of the same size.
- [x] 7.8 Add `site.fileLink(value)` to `site/shared/sitesync.js`: a download link for the hash form and nothing else; verify with JS tests `file_value_becomes_a_download_link` and `file_value_holding_an_address_builds_nothing`.

## 8. Pull with a store, and the media commands

- [x] 8.1 Keep accepted uploads in `<state>/media/`; before writing rows, `stat`, `put` what is missing, then `get` and hash every newly named file; write no rows file on any failure; name the requirement "A row is written only after its file is read back" and run `cargo test -p sitesync-sdk --test merge`; verify with `unreachable_store_writes_no_row`, `put_reported_but_not_stored_writes_no_row`, `existing_object_with_same_size_other_content_writes_no_row`, `two_rows_share_one_stored_upload` and `removed_photo_row_leaves_its_object`.
- [x] 8.2 Keep a pulled value in name form only when a row in git names it or the store returns it with the right hash; verify with `restored_row_naming_a_stored_file_is_kept` and `well_formed_name_the_store_lacks_is_skipped`.
- [x] 8.3 Check a file from the verified media folder against its name on every use; verify with `file_edited_in_the_media_folder_is_refused`.
- [x] 8.4 Add `sitesync media check`; verify with `missing_object_is_reported` and `unnamed_objects_are_listed_without_failing`.
- [x] 8.5 Add `sitesync media fetch` with `--fresh`; verify with `second_fetch_sends_no_get` and `damaged_object_is_reported_by_a_fresh_fetch`.
- [x] 8.6 Add `sitesync media push` with `--from DIR` and `--repair`; verify with `images_moved_out_of_git_reach_the_store`, `empty_bucket_is_refilled`, `source_file_not_matching_its_name_is_not_sent`, `same_size_corruption_is_repaired` and `push_without_repair_sends_no_put_for_a_stored_name`.
- [x] 8.7 Add `sitesync media import FILE...`, hashing while reading and never holding a whole file in memory; verify with `large_video_is_imported_and_read_back`, `photo_given_to_import_is_refused`, `symlink_given_to_import_is_refused` and `file_line_over_8_mib_is_skipped`.

## 9. Backup

- [x] 9.1 Add `sitesync backup --out OUT`: refuse an existing `OUT`, an `OUT` inside either checkout, a data root that fails `check`, uncommitted rows and a missing or mismatched upload; write `sitesync-data.json`, `data/` and `media/`; verify with `backup_holds_private_rows_and_their_files`, `same_backup_twice_is_identical`, `backup_into_an_existing_folder_is_refused`, `backup_into_the_app_checkout_is_refused` and `backup_names_a_missing_upload`.
- [x] 9.2 Add `sitesync backup --verify OUT`; verify with `copied_backup_verifies`, `same_size_corruption_in_a_backup_is_reported`, `row_edited_in_a_backup_is_reported`, `stray_file_in_a_backup_is_reported` and `backup_verify_changes_nothing`.
- [ ] 9.3 Add the restore test with made-up data: from a backup folder alone, fill an empty data checkout, an empty fake store and an empty fake host, then confirm `media check`, `media fetch --fresh`, a second `plan --restore` and a `pull` report nothing to do, every row id is the backup's, and a tombstoned row is in no rows file, export or restore request; name it `site_is_restored_from_a_backup_into_empty_targets`.

## 10. `sitesync-s3`

- [x] 10.1 Read the documentation of `curl`'s `--aws-sigv4` and of Backblaze B2's S3-compatible interface and application keys, and record in `docs/media-store.md` only what they state: the endpoint and region form, the requests used, how a key is limited to one bucket, and how a bucket keeps versions.
- [x] 10.2 Add the crate `crates/sitesync-s3` with the standard library alone and `unsafe_code = "forbid"`; read and check its settings before any connection; verify with `plain_http_endpoint_is_refused`, `missing_key_starts_no_curl`, `bucket_shaped_like_an_option_is_refused` and `describe_needs_no_settings`.
- [x] 10.3 Run `curl` with an argument list, the key in a configuration on standard input, no redirects and the configured host only; verify with a stand-in `curl` that records its arguments and input: `key_is_in_no_argument`, `redirect_to_another_host_is_not_followed` and `storage_error_repeating_headers_leaks_no_key`.
- [x] 10.4 Answer errors with the request, the object and the status only; verify with `denied_put_repeats_no_response_body`.
- [x] 10.5 Serve `stat`, `list`, `put` and `get` under `<prefix><name>`; refuse any other name; leave other objects out of `list`; write a fetched object through a temporary file and a rename; verify with `name_shaped_like_a_path_starts_no_curl`, `foreign_object_under_the_prefix_is_not_listed`, `download_that_stops_halfway_leaves_no_file`, `get_folder_that_is_a_link_is_refused` and `refused_upload_is_not_counted_as_stored`.
- [x] 10.6 Confirm `mise run deps:check` lists no package outside the workspace.

## 11. Scheduled sync

- [x] 11.1 Add `pull --detailed-exitcode`: 0 for no change and 3 for a change when the pull is a full copy, 1 when a read was incomplete or a row was skipped for its schema; verify with `pull_with_nothing_new_exits_0`, `pull_with_new_rows_exits_3`, `truncated_read_exits_1`, `schema_skip_exits_1_after_writing` and `pull_needing_an_agent_still_exits_4`.
- [x] 11.2 Show that a pull's rows files do not depend on when it runs; verify with `same_pull_twice_gives_the_same_files`.
- [x] 11.3 Add `docs/examples/data-sync.yml` and a check in `mise run ci` that reads it: every action named by a commit, permissions limited to contents and pull requests, a concurrency group, a fixed branch, a push without force, no artifact upload, a state folder outside the checkout; verify with `action_named_by_a_tag_fails_ci`, `added_permission_fails_ci` and `artifact_upload_fails_ci`.

## 12. Documentation and integration

- [ ] 12.1 Write `docs/data-repository.md`: the id, `--data` with `--state`, private and published collections, the export and a build that sees only it, tombstones, a migration and its check, moving an existing site, and the recovery table.
- [x] 12.2 Write `docs/media-store.md`: the `media` key, the `file` type and what a stored file keeps, the `stores` entry and the launcher, the store requests for someone writing a store program, the `media` and `backup` commands, importing a large file, and the B2 profile from task 10.1.
- [x] 12.3 Update `docs/manifest.md`, `docs/rows.md`, `docs/adapters.md`, `docs/security.md` and `docs/architecture.md`, and the README; after the README changes, run the `assess-readme-style` and `assess-readme-purpose` skills and resolve what they report.
- [ ] 12.4 Run `mise run ci` and confirm every test named above passes.
