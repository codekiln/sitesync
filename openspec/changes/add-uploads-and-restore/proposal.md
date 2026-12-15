# Proposal

## Why

A reader can upload an image on a Claude artifact through the `upload` ability, but sitesync has no way to bring it into git, so the image lives only on the host that took it and git is not the record. A host can also lose its own rows: an artifact's database is cleared, or a copy is deleted and published again. Today the host then holds nothing, `pull` stops at the removal guard, and a reader can no longer change or take back a `state` row they made there. Issue #7 asks for both: images in git as hash-named files, and `restore` to put a host's rows back from git.

## What Changes

- The manifest gains a field type `image`, with an optional `max_bytes` of at most 4 MiB (default 2 MiB). An `image` field holds the name of a file in the site's `data/files/` folder, `<sha256>.<ext>`, which the core computes. It is not text a reader writes.
- A pull answer may carry the bytes of the images its rows point to, base64-encoded, one file per line. The core decodes each, checks its SHA-256, accepts it only by its leading signature as a still PNG, JPEG, GIF or WebP, refuses SVG, animations and every other type, refuses it over the field's `max_bytes` or past the pixel caps, rebuilds it from the parts needed to show it (dropping Exif, XMP, IPTC and text, keeping only orientation), and writes it as `data/files/<sha256>.<ext>`. The adapter never names a path or an extension. A pull may add at most 64 MiB and 200 files without `--allow-large-files`.
- `pull` writes the files the merged rows name, removes files no row names, and keeps git's `state` row for a row it had to skip, so one bad upload neither blocks nor deletes anything.
- `check` applies every acceptance rule to each file in `data/files/` and reports a file no row names.
- The `describe` answer gains two optional flags, `files` and `restore`. `plan`, `pull` and `check --adapters` refuse a copy with `write` access to an `image` collection whose adapter does not set `files`. The adapters file gains `tools.restore`, the write tools allowed only during a restore.
- The Claude adapter reads uploads with `list_assets` and `read_asset`, and sets `files`. The ChatGPT adapter sets neither flag in this change: the Sites plugin offers no tool that reads the Site's file storage. An `image` collection must give the ChatGPT and Pages copies `link` or `none`.
- A new step, `restore`, puts back the rows git holds whose origin is one copy, for a copy whose host lost them. `sitesync plan --restore COPY` reads the host first and plans a collection only when git already holds every row the host holds, and a `state` collection only when the host holds none of it. It writes a reader's rows only where the host holds no list of that collection for that reader, sends only rows a pull brought from that same copy, and prints every row it will write. `apply` runs only that plan and sends the missing rows through the adapter's `restore` request and then reads the host again to confirm. A restore never changes or removes a row the host holds, never sends another host's rows or a `git` row, can resume after stopping halfway, and is idempotent. Image rows are restored by file name. The Claude adapter writes each reader's list for the collection with `db_write`, in batches of 50 documents, and sets `restore`.
- The site's build copies the files rows name into each copy's build, so the build digest covers the images. `site/shared/sitesync.js` shows an `image` value only as an `img` source built from the hash-named file, or through the host's own asset lookup.
- A demo collection with an image round-trips an upload from a Claude artifact into git.

## Capabilities

### New Capabilities

- `uploaded-files`: the `image` field type, the checks on uploaded bytes, the hash-named file and pointer, and what `check` reports about files.
- `host-restore`: the restore step in `plan` and `apply`, which rows it sends, and what it never does.

### Modified Capabilities

- `adapter-protocol`: `describe` gains `files` and `restore`; a pull request names image fields; a pull answer may carry file and skipped lines; a new `restore` request and answer; write tools are listed per operation.
- `row-merge`: `pull` accepts an `image` field only with a matching file or a file git holds, writes and removes files with the rows, keeps a skipped `state` row, and requires a plain author id.
- `site-check`: the parser accepts `image` and refuses an `image` field on a copy whose access is `form`.
- `claude-adapter`: reads uploads with `list_assets` and `read_asset`, restores one field of each reader's document with `db_write` in batches, and describes `files` and `restore`.

## Impact

- Code: `crates/sitesync-sdk/src/manifest.rs`, `merge.rs`, `site.rs`, `protocol.rs`, `publish.rs`, `sync.rs`; a new `files` module for signatures, metadata removal and base64; `crates/sitesync/src/main.rs`; `crates/sitesync-claude`; `crates/sitesync-agent-step` (size limits for `read_asset` and `db_write`); `site/shared/sitesync.js` and the demo build.
- No new crate: base64, the image signatures and the metadata removal are small enough for the standard library.
- Repository size: images are committed to git. A site that expects many images should cap `max_bytes` low; large-file storage outside git is out of scope.
- Docs: `docs/manifest.md`, `docs/adapters.md`, `docs/security.md`, `docs/architecture.md`, README compatibility table.
