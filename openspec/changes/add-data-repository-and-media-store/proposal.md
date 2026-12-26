# Proposal

## Why

A sitesync site keeps its code and its readers' data in one repository: `sitesync.json` and the build beside `data/`, with uploaded images committed under `data/files/`. Code and data change at different rates and need different access. A site with public code may hold rows that should stay private, and a site whose readers upload files grows its repository with every upload, in a history no later commit can shrink. Issue #182 asks for a site whose rows live in a separate, possibly private, data repository and whose media lives in object storage.

## What Changes

- The manifest gains `data`, an opaque id such as `{"id": "k7q2m9x4c1v8b3n6"}` that names no repository. For such a site, `check`, `pull`, `plan`, `apply` and the new commands take `--data DIR`, an absolute folder in a checkout of the data repository. That folder holds `sitesync-data.json`, with the same id and the rows' schema number, beside ordinary `data/<collection>.jsonl` files. Rows are read and written only there.
- A site with `data` needs `--state`, outside both checkouts. Its commands print counts by default: ids only with `--show-ids`, rows only with `--show-rows`, and never the text an adapter or store program wrote, which is saved in the state folder.
- A collection of a site with `data` is private unless it says `"publish": true`. A new command, `sitesync export`, writes the published collections' rows and the uploads they name to `<state>/export/`, which is the build's only data input. `plan` refuses an export that does not match the data checkout's commit.
- `pull` refuses the default branch of the data checkout, and stops when the data checkout's branch, commit or rows files changed while it ran. `plan` and every work order record the app commit and the data commit; `apply` and `resume` refuse a change in either. A copy's record gains `data_commit`.
- A rows file may hold a tombstone, `{"id":…,"host":…,"host_id":…,"removed":true}`, for a row the owner removed. `pull` and `plan --restore` never bring a tombstoned row back.
- The manifest gains `schema`, a number the owner raises when the shape of the rows changes. The owner rewrites the rows files by any means; `sitesync check --migrated-from REV` compares the result with the earlier commit and reports a lost row, a changed id, or a field whose values are gone unless the owner named it.
- A pulled row may say which schema wrote it. `pull` skips a row from a schema other than the manifest's, older or newer, counts it, and keeps git's row. No field is dropped from it.
- The manifest gains `media`, such as `{"store": "photos"}`. For such a site an upload is kept in the named store under the name its row holds, `<sha256>.<ext>`; nothing is written to `data/files/`, and `check` reports any file there. `pull` writes a row only after it has read the row's file back from the store and found the hash in its name.
- A new field type, `file`, holds a PDF, MP3, MP4 or WAV file, accepted by its leading signature and allowed only in a site with `media`. The checks on an `image` field are unchanged, and a `file` field refuses an image. A host adapter carries a file of at most 8 MiB; `sitesync media import` brings a larger one from the owner's disk, hashed as it is read.
- The user's adapters file gains `stores`, which maps a store's name to a store program and its environment, under the same rules as an adapter. The core sends the program requests to describe itself and to look up, list, store and fetch objects. No request removes an object. The storage key reaches the store program only from a launcher script the user names as the program; the core refuses a store entry whose environment holds a key, reads no credential and opens no network connection.
- New commands: `sitesync media check`, `media fetch`, `media import` and `media push` report, download, add and upload a site's stored files, each file checked against its name; `sitesync backup` writes and verifies a plain folder that holds the rows files and every file they name.
- A new program, `sitesync-s3`, is the first store program. It serves any S3-compatible store by running `curl`, with its endpoint, region, bucket, prefix and key from its environment. The docs give a Backblaze B2 profile.
- `pull` gains `--detailed-exitcode`, which exits 3 for new rows, 0 for none and 1 for a pull that is not a full copy of the host. The docs gain an example scheduled workflow for a data repository, which pulls on a fixed branch and opens a pull request.
- `add-uploads-and-restore` stays as it is, and this change modifies none of its requirements. A site keeps uploads in git, as that change built, or in a named store. design.md gives the reasons.

## Capabilities

### New Capabilities

- `data-repository`: the manifest's `data` id, the `--data` folder and its `sitesync-data.json`, the state folder rule, what a site with private rows prints, published collections and the export folder, tombstones, and what a plan and a work order record about the two checkouts.
- `data-schema`: the schema number, the check of a migration's result against an earlier commit, and how `pull` treats a row written under another schema.
- `media-store`: the manifest's `media` key, the `file` field type, store programs in the adapters file, the store requests and the checks on their answers, how `pull` uses a store, and the `media` commands.
- `data-backup`: the backup folder, what `sitesync backup` writes and verifies, and restoring from one into empty targets.
- `s3-store`: `sitesync-s3`, its settings and what it refuses.
- `data-sync`: `pull --detailed-exitcode` and the example scheduled workflow.

### Modified Capabilities

- `copy-publish`: a copy's record may hold `data_commit`; `apply` checks the data checkout and the export as it checks the site's checkout.
- `row-merge`: `pull` refuses the default branch of the checkout that holds the rows.
- `adapter-protocol`: `describe` may say `row_schema`, and a pulled row may carry `schema`.
- `claude-adapter`, `chatgpt-adapter`, `pages-adapter`: each reports the schema stored with a row: in the reader's document, in a `schema` column of the rows table, and in a `schema:<N>` label the issue form applies.

## Impact

- Code: `crates/sitesync-sdk/src/manifest.rs`, `site.rs`, `merge.rs`, `publish.rs`, `sync.rs`, `adapter.rs`, `agent.rs`, `protocol.rs`, `record.rs`, `restore.rs`, `git.rs`, `files.rs`; new SDK modules for the data root, the export, the backup and the store requests; `crates/sitesync/src/main.rs`; a test-only `sitesync-fake-store` beside the fake adapter; a new crate `crates/sitesync-s3`; the three host adapters, which report a row's schema; `site/shared/sitesync.js` and the demo build.
- No third-party crate. `sitesync-s3` runs `curl` the way `sitesync-pages` runs `git` and `gh`, so `mise run deps:check` still lists only the workspace.
- A site without `data`, `schema` or `media` in its manifest behaves as before, and the demos in this repository keep their rows and images in git.
- Tests use a fake store, a stand-in for `curl`, and made-up names such as the bucket `example-recipes-media`. No real bucket or key is created, and no live run is added.
- Docs: new `docs/data-repository.md` and `docs/media-store.md`; updates to `docs/manifest.md`, `docs/rows.md`, `docs/adapters.md`, `docs/security.md` and `docs/architecture.md`; a README note.
