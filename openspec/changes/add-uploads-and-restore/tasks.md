# Tasks

Each refusal gets a test named for the attack, as AGENTS.md asks; the names below are the ones to use.

## 1. The image field type and author ids

- [x] 1.1 Add `Type::Image { max_bytes }` to `manifest.rs`, with the 2 MiB default and 4 MiB cap, and refuse an `image` field in a `reach: host` collection or on a copy with `form` access; verify with `image_max_bytes_above_cap_is_refused`, `image_field_through_a_form_is_refused` and `image_field_kept_on_host_is_refused`.
- [x] 1.2 Check an `image` value in a git row as `<64 hex>.<png|jpg|gif|webp>` naming a regular file in `data/files/` in `site.rs`; verify with `image_value_shaped_like_a_path_is_reported` and `image_value_holding_an_address_is_reported`.
- [x] 1.3 Keep `author_id` only when it matches `[A-Za-z0-9_-]{1,128}` in `pull`, and report one that breaks it in `check`; verify with `author_id_shaped_like_a_path_is_dropped` and `hand_written_author_id_with_slash_is_reported`.
- [x] 1.4 Document the `image` type, `max_bytes` and the author-id rule in `docs/manifest.md` and `docs/rows.md`; verify the example manifest passes `sitesync check`.

## 2. Checking and rebuilding uploaded bytes

- [x] 2.1 Add a `files` module with standard base64 decoding and SHA-256 through `digest`; verify with `base64_with_bad_padding_is_refused`, `base64_with_foreign_characters_is_refused` and known-answer tests.
- [x] 2.2 Recognize PNG, JPEG, GIF and WebP by signature and choose the extension from it; verify with `svg_named_as_png_is_refused`, `html_file_is_refused` and `jpeg_reported_as_gif_gets_jpg`.
- [x] 2.3 Walk each type to its end with a cap of 10,000 parts, check every header, frame and start-of-frame marker against 1 to 8,192 pixels a side and 25,000,000 pixels, and refuse animation; verify with `png_declaring_huge_dimensions_is_refused`, `gif_frame_larger_than_its_screen_is_refused`, `webp_frame_larger_than_its_canvas_is_refused`, `jpeg_with_zero_height_is_refused`, `jpeg_with_two_start_of_frame_markers_is_refused`, `animated_gif_is_refused`, `animated_png_is_refused`, `animated_webp_is_refused`, `chunk_flood_is_refused` and `png_chunk_length_past_end_is_refused`.
- [x] 2.4 Rebuild each type from its list of display parts, cut bytes after the end marker, rewrite WebP's RIFF size and clear `VP8X` metadata flags, and keep JPEG orientation in a new APP1; verify with `jpeg_gps_exif_is_removed_orientation_kept`, `jpeg_iptc_is_removed`, `jpeg_second_picture_in_app2_is_removed`, `bytes_after_jpeg_end_are_cut`, `png_text_and_private_chunks_are_removed`, `webp_exif_chunk_is_removed_and_size_rewritten`, `gif_xmp_application_extension_is_removed`, and that rebuilding a rebuilt file changes nothing.
- [x] 2.5 Write `data/files/<sha256>.<ext>` through a temporary file and a rename, refusing a symbolic link at any folder from the site's root and an existing entry that is not a regular file or holds other bytes; verify with `data_folder_symlink_is_refused`, `files_folder_symlink_is_refused`, `fifo_at_file_path_is_refused` and `existing_file_with_other_bytes_is_refused`.
- [x] 2.6 Make `check` apply every rule above to each entry in `data/files/`, including the smallest `max_bytes` of the fields naming a file and "rebuilding would change it", and report a file no row names, all with exit 1; verify with `hand_committed_photo_with_gps_is_reported`, `hand_edited_file_is_reported`, `file_over_the_smallest_field_cap_is_reported`, `unused_file_is_reported` and `stray_entry_in_files_is_reported`.
- [x] 2.7 Document the file checks in `docs/security.md`.

## 3. Files in the adapter protocol and pull

- [x] 3.1 Accept `files` and `restore` in `describe`, make `check --adapters` report, and `plan` and `pull` exit 2 for `write` on an image collection whose adapter lacks `files`; verify with `image_collection_on_adapter_without_files_is_refused`.
- [x] 3.2 Send `images` and, for append collections, `have` in pull requests; verify with a fake-adapter test that `have` lists the copy's host ids.
- [x] 3.3 Accept `{"file":…}` and `{"skipped":…}` lines with exactly their keys; refuse a bad `ref`, a hash mismatch, one `ref` with two different files anywhere in the pull, and more than 64 MiB or 200 new files without `--allow-large-files`; ignore and count file lines no row names; verify with `file_line_with_unknown_key_is_refused`, `file_ref_shaped_like_a_path_is_refused`, `same_ref_with_other_bytes_on_a_later_page_is_refused`, `file_bytes_not_matching_sha256_are_refused`, `file_flood_without_flag_is_refused` and `unnamed_file_line_is_not_written`.
- [x] 3.4 Resolve `image` values in `pull`: a file line by `ref`, a name of a file git holds, or an append row in `have`; skip anything else; keep git's `state` row for each skipped host id; write files the final rows name before the rows files, none when no rows file is written, then remove files no row names; verify with `row_pointing_to_missing_file_is_skipped`, `two_rows_share_one_file`, `restored_row_naming_a_git_file_is_kept`, `skipped_state_row_keeps_its_git_version`, `removal_guard_leaves_files_unchanged`, `duplicate_append_row_with_other_image_writes_no_file` and `removed_photo_row_removes_its_file`.
- [x] 3.5 Refuse `pull` from a rows file for a collection with an `image` field; verify with `rows_file_for_image_collection_is_refused`.
- [x] 3.6 Document file and skipped lines, `images` and `have` in `docs/adapters.md`.

## 4. Restore in the core

- [x] 4.1 Accept `tools.restore` in the adapters file, refuse a tool listed twice across the three lists, and allow `tools.write` only in a publish and `tools.restore` only in a restore; verify with `publish_asking_for_restore_tool_is_refused`, `restore_asking_for_publish_tool_is_refused`, `pull_asking_for_db_write_is_refused` and `tool_in_write_and_restore_is_refused`.
- [ ] 4.2 Add `plan --restore COPY`: read without file bytes, plan a collection only when git holds every host row unchanged, and a `state` collection only when the host holds none; plan a reader's rows only when the host holds no list of that collection for the reader; record the host rows' digest and the record's `host_id`, and print the record's address and every planned row; refuse an adapter without `restore`; verify with `restore_lists_only_missing_rows_of_that_copy`, `restore_never_sends_git_or_other_host_rows`, `restore_of_one_copy_leaves_another_copy_on_the_same_adapter`, `restore_never_adds_to_a_list_that_exists`, `restore_plan_prints_every_row`, `restore_needs_a_complete_read`, `restore_waits_for_a_pull_when_host_has_new_rows`, `restore_skips_state_collection_host_partly_holds` and `restore_refuses_adapter_without_restore`.
- [ ] 4.3 Add the `restore` request with `v`, `record`, `key` and rows exactly as git holds them, and its answer; verify with `restore_answer_with_wrong_count_is_refused`.
- [ ] 4.4 In `apply`, run a restore step only from the plan given, checked by its digest, and refuse it when the record's `host_id` differs from the plan's; read the host before the write and go on only when it holds the plan's rows plus some planned rows; send only the rows still missing; after the answer, read the host again and require exactly the plan's rows plus every planned row; make `resume` skip the "host unchanged" check after a write's result is saved; verify with `restore_refused_when_record_host_id_changed`, `restore_refused_when_host_changed_since_plan`, `restore_resumes_after_stopping_halfway`, `restore_reported_but_not_written_is_caught`, `resume_after_restore_write_completes`, and that a second `plan --restore` and a `pull` afterwards change nothing.
- [ ] 4.5 Document restore in `docs/architecture.md`, `docs/adapters.md` (including running the write rounds in a session with only the restore tools) and the README.

## 5. The Claude adapter

- [ ] 5.1 Read uploads with `list_assets` and `read_asset` in parts, once per asset, skipping rows in `have` and values that are file names, stopping past `max_bytes`, and answering `skipped` lines for bad assets while the read stays complete; verify with `asset_larger_than_max_bytes_is_not_read`, `joined_parts_not_matching_listed_hash_are_skipped`, `asset_that_keeps_sending_parts_is_skipped`, `asset_not_readable_is_skipped` and `asset_read_once_for_two_rows`.
- [ ] 5.2 Restore with `db_list`, then `merge` of the collection's field per reader in `readers/<author id>`, holding only the restored rows and refused for a reader whose field exists, conditioned on the version read or on absence, in batches of 50 documents per round with a key per batch; verify with `restore_row_naming_another_reader_is_refused`, `restore_row_without_author_id_is_refused`, `restore_leaves_other_fields_of_the_document`, `restore_refuses_reader_whose_list_exists`, `restore_create_raced_by_reader_fails_closed` and `restore_of_51_readers_uses_two_batches`.
- [ ] 5.3 Describe `files: true` and `restore: true`, name the record's artifact in every call, and add `list_assets`, `read_asset` and `db_write` with their result size limits in `sitesync-agent-step`; verify with `every_restore_call_names_the_record_artifact`; document in `docs/adapters.md`.

## 6. The build and a demo

- [ ] 6.1 Copy only the files rows name into each `dist/<copy>/files/` in the demo build, and in `site/shared/sitesync.js` build `files/<name>` only from the hash form, resolve a live value only through the host's asset lookup, and show nothing for an address; verify with JS tests `image_value_holding_an_address_loads_nothing` and `hash_named_value_becomes_files_path`.
- [ ] 6.2 Add an image collection to a demo whose Claude copy uses `upload` and whose Pages and ChatGPT copies link to it; verify `sitesync check` passes and the page shows a sample image from git.

## 7. Integration

- [ ] 7.1 Run `mise run ci` and confirm every test named above passes and `deps:check` lists no new package.
- [ ] 7.2 In a live run on a test artifact, upload a phone photo, `pull` it into git on a branch, and confirm the file's name, type, orientation and missing location; record the content type and `nosniff` header each host serves the published file with; then clear the artifact's database, `plan --restore claude` and `apply`, and confirm a second plan and a pull change nothing.
