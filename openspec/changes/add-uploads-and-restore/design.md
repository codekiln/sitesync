# Design

## Context

See proposal.md for why. The facts that shape the approach:

- A Claude artifact's `upload` ability stores a file as an artifact asset. A reader can upload only when they can edit the artifact. The page's `upload(file)` returns `{id, url, size, type}`, and the page stores the `id` in the reader's row.
- The claude-artifacts connector reads an asset with `read_asset`, which returns a non-text file as base64, in parts of up to 4 MiB, and `list_assets` gives each asset's size, type and SHA-256. Both work only on an artifact the user owns. Neither says which reader uploaded an asset.
- The ChatGPT Sites plugin has no tool that reads the Site's file storage (R2). A ChatGPT copy cannot pull images until it has one.
- A pull answer is one JSON line per row, `{"row":…}`, and a last line with `ok`, `cursor` and `complete`. One line may be 16 MiB, and one pull may read 256 MiB.
- `db_write` writes up to 50 operations that commit all or none. An operation on a document that exists needs `ifVersion`; one without it succeeds only when the document does not exist. `merge` writes only the given fields. It takes an idempotency key.
- The report's invariants that apply: git holds the record; a host's store is an inbox; every row has one origin, stamped by the core; an adapter never supplies a path; uploaded files are accepted by signature from a short list, capped in size, named by hash, SVG refused.

## Goals / Non-Goals

**Goals:**

- An image a reader uploads on a Claude artifact reaches git through `pull` as `data/files/<sha256>.<ext>`, with the row pointing to it, and every copy shows it after its next publish.
- `check` can prove offline that every file in git is a still image of one of the four types, matches its name, holds no metadata beyond display data, fits its caps, and is used.
- A host that lost its rows gets them back from git through `plan` and `apply`, image rows included.

**Non-Goals:**

- Images from ChatGPT Sites or from GitHub issue forms.
- Large-file storage outside git (git-annex, Git LFS, a DVC remote). The report names them as prior art; this change commits small images to git and caps them.
- Animated images, resizing, re-encoding, or scanning images for content.
- Restoring a collection the host still partly holds, adding rows to a reader's list that still exists on the host, or restoring rows git never held.
- Proving that a row in git came from a pull. Rows reach `main` through reviewed pull requests; `check` cannot tell a hand-written `claude` row from a pulled one.

## Decisions

### Bytes travel in their own lines of the pull answer

A pull answer may hold `{"file":{"ref","sha256","base64"}}` lines beside its `{"row":…}` lines. The core decodes, hashes, checks and writes. Each file is one line, so a 4 MiB image (about 5.4 MiB of base64) fits the 16 MiB line limit. A pull may add at most 64 MiB and 200 new files unless the user passes `--allow-large-files`.

- Alternative: the adapter writes bytes to a staged file under the state folder and names it. Rejected: the adapter would choose a path, which the report forbids, and the core would trust a file it did not write.
- Alternative: the agent saves `read_asset`'s result and the core reads it. Rejected: the core would parse a host-specific result, which belongs in the adapter.

### The pull request names image fields and the rows git holds

A `pull` request for a collection with `image` fields carries `images` (each field's `max_bytes`) so the adapter can skip an oversized asset before reading it, and, for an `append` collection, `have` (the copy's host ids git holds) so the adapter does not read their assets again. Append rows never change, so git's file stays right for them. A `state` collection's assets are read on every pull, within the per-pull caps.

### The core computes the file name and the extension

The adapter sends a host id (`ref`) and bytes. The core chooses the extension from the leading signature, rebuilds the file from its display parts, hashes the result and writes `data/files/<sha256>.<ext>`. The row's `image` value becomes that name. The `sha256` in the file line only checks that the bytes arrived whole. A `ref` given twice with different bytes in one pull refuses the whole pull.

### Four still image types, with caps on every frame

PNG, JPEG, GIF and WebP cover photos and screenshots. SVG is refused because it can carry script. Animated images are refused, so a small file cannot hold thousands of frames. Every header, frame and start-of-frame marker must declare 1 to 8,192 pixels a side and at most 25,000,000 pixels; at that size a visitor's browser needs about 100 MB to decode the image. A file may hold at most 10,000 segments or chunks, so the core's walk over it is bounded. The parsing reads headers and chunk lists only; it decodes no pixels, so it needs no crate.

### Keep a named list of display parts, drop the rest

Each type is rebuilt from a list of parts known to hold only what is needed to show the image (listed in the `uploaded-files` spec); every other part is dropped, and bytes after the end marker are cut. A list of what to remove would miss IPTC, multi-picture JPEGs with their own Exif, GIF XMP and private chunks. JPEG orientation is the one value kept from Exif, in a new APP1 that holds only it, so portrait phone photos stay upright. Hashing after rebuilding makes the name stable however often the same upload is pulled, and `check` reports a file that rebuilding would change.

### Files follow the rows that name them

Files are shared across collections in `data/files/`, so two rows with the same image store it once. After merging, `pull` writes the files the final rows name, then the rows files, then removes files no row names. A crash leaves at most extra files, which `check` reports and the next pull removes. Git history keeps a removed file. The build copies only files a row names into `dist/<copy>/files/`, so the build digest covers them and a removed photo stops being published at the next publish.

### A skipped row keeps its state row in git

A reader can write a row pointing to a missing or oversized asset. If that made the read incomplete, one reader could stop every `state` pull of the collection. The adapter instead answers a `skipped` line for the row and keeps the read complete. The core keeps git's row for every skipped host id and replaces only the others, so a bad image neither blocks the collection nor deletes a row.

### Restore is a plan step, only for a host git fully covers

`plan --restore COPY` reads the host the way `pull` does, without file bytes, and plans a collection only when every row the host holds is in git unchanged. A `state` collection is planned only when the host holds none of it. These rules keep "a host's store is an inbox": the host gets back only rows that came from it, a reader's newer row stops the restore until it is pulled, and a reaction a reader took back is not brought back while the reader still has others.

Within a collection the plan goes reader by reader. It plans a reader's rows only when the host holds no list of that collection for the reader: no document, or a document without that field. In an `append` collection a reader's deletion looks the same as a lost store, so a list that exists is never added to.

Only rows a pull brought from the restored copy are sent. `pull` stamps every row with the name of the copy it read, so the rows' ids start with that copy's name, and two copies on the same adapter, such as `claude` and `claude-team`, never share rows. A row written in git or pulled from any other copy stays out.

The plan prints the copy record's address and `host_id`, then every row it would write. `apply` runs only that plan, checked by its digest, and refuses it when the record's `host_id` has changed since, so a copy published to a new artifact needs a new plan that names the new artifact.

`apply` reads the host again and goes on when the host holds the plan's rows plus some planned rows, so a restore that stopped halfway can run again from the same plan. After the adapter answers, the core reads the host again and requires exactly the plan's rows plus every planned row. That read, not the adapter's count, decides success.

- Alternative: restore as part of `apply` for a republished copy. Rejected: a publish should not write reader data without a separate, visible step.
- Alternative: mark pull commits and restore only rows whose last change was a pull (Fable's finding 3). Rejected for now: rows reach `main` only through reviewed pull requests, and the plan prints every row for the person who runs it.
- Alternative: record in each row the artifact or Site it was pulled from, and restore only into that one. Rejected: a restore's main use is a copy published again to a new artifact, so the rows must go to the artifact the record names now. The plan names that artifact, and `apply` checks the record has not changed since.

### The restore read reports each reader's list

Rows alone cannot tell a reader who deleted all their rows from a reader whose list was lost. The read `plan --restore` makes is therefore a `pull` request with `"lists": true` and no `have`. An adapter that says `restore: true` answers it with no file lines and no skipped lines, puts the host's own value in each `image` field, and adds one line `{"list":{"author":"<author id>"}}` for every reader whose list of the collection exists on the host, empty or not. The last page says `"lists": true` as well, so an adapter that ignored the request key cannot pass its ordinary pull answer off as a list read.

The core treats the read as incomplete, and plans nothing for the collection, when a page says `complete: false`, when a row has no `list` line for its author, or when a row would be skipped by the merge's field checks. It refuses the whole answer for a duplicate `list` line, a `list` line in an answer to a request without `lists`, a last page without `"lists": true`, or a file or skipped line, since an adapter that says `restore` is told to send none in a list read.

An `image` value matches git only when it is the same file name. A host value that is still an upload's `ref` cannot be compared without its bytes, so a collection holding one is not planned and the plan says to pull first. A restore's main use is a host that lost its store, where no such value remains.

A row is planned only when its `host` is the copy, its id is the copy's name, a colon and its `host_id`, and it has an author id; the plan counts rows left out for a missing author id. The plan's digest covers the rows the host holds and the authors with a `list` line, so a reader who creates an empty list after the plan changes the digest. `apply`'s read before the write accepts, for each planned reader, either no list or a list holding exactly that reader's planned rows, which a stopped restore already wrote; any other list stops the step. The adapter's write is conditioned on the version it read or on absence, which covers a reader who writes between that read and the write.

### Restore writes only one field of each reader's document

The Claude adapter writes each reader's list for the collection, holding only the restored rows, with a `merge` operation, so other collections in the document, including `reach: host` data, are untouched. It conditions each document on the version it read, or on its absence, writes at most 50 documents per call, and builds each call's idempotency key from the restore request's `key`, the batch number and the versions read. Each batch is its own round, after the read round. The `key` is `sha256:` and the SHA-256 of the step as the plan file holds it, so it covers the collection and every row to write, and two steps whose hosts are both empty still get different keys.

### Write tools are listed per operation

The adapters file gains `tools.restore`. A tool listed there may be called only during a `restore`, and a tool in `tools.write` only during a `publish`. A hostile adapter therefore cannot ask for `db_write` in a publish, or for `publish_files` in a restore.

## Review findings

Three models reviewed the first draft: a Fable 5.2 subagent, GPT 6.2 Sol through `codex exec`, and Gemini 4 Neon through `cursor-agent`. Each finding below names the reviewers who raised it and how it was resolved.

| Finding | Raised by | Resolution |
| --- | --- | --- |
| Restore brings back a row a reader removed, and appends a stale `state` row beside a newer one. | Fable, GPT, Gemini | Restore plans a collection only when git holds every host row; a `state` collection only when the host holds none. |
| A forged or truncated `db_list` result, or a whole-document write, can remove rows and `reach: host` data. | Gemini, GPT, Fable | `merge` of one field; the core reads the host after the restore and requires the exact expected rows. |
| The core cannot bound `db_write`'s arguments; any write tool was allowed in either step. | GPT, Fable, Gemini | `tools.restore` per operation; the read after the restore; the adapter names the record's artifact in every call. The remaining trust in the user-chosen adapter is stated under Risks. |
| `resume` repeating the "host unchanged" check refuses every restore after its write. | Gemini, GPT | `resume` repeats `apply`'s checks only before a write; afterwards it checks the order and the checkout and then verifies by reading. |
| An author id could be `../admin` and send a restore to another document; `<reader>-<row>` is ambiguous. | Gemini, GPT, Fable | Author ids must match `[A-Za-z0-9_-]{1,128}`; the adapter splits a host id at its known author id. |
| One bad image makes every `state` pull incomplete; a core-skipped row could be deleted by the replacement. | Fable, GPT, Gemini | `skipped` lines keep the read complete; git keeps the row for every skipped host id. |
| Every pull reads every asset again and reaches the 256 MiB limit. | Fable, Gemini | `have` for append collections; per-pull caps of 64 MiB and 200 files; restore reads no bytes. |
| Removing a named list of metadata misses IPTC, MPF, GIF XMP, private chunks and trailing bytes; WebP needs its sizes rewritten; orientation is lost. | Fable, Gemini, GPT | Rebuild from a named list of display parts per type (one requirement per type), cut trailing bytes, rewrite RIFF size and `VP8X` flags, keep orientation alone. |
| The pixel cap reads one header only; animations and chunk floods exhaust memory. | Gemini, Fable, GPT | Cap every frame and start-of-frame marker, refuse animation, refuse height 0 and `DNL`, cap total pixels and part count. |
| `check` does not apply the acceptance rules to hand-committed files. | Fable, Gemini, GPT | `check` applies every rule, including the smallest `max_bytes` and "rebuilding would change it". |
| A 64 MiB page cannot fit a 16 MiB line; refs repeat across pages; unnamed file entries. | Gemini, Fable, GPT | One file per line; refs checked across the whole pull; unnamed files ignored and counted; `max_bytes` on bytes as sent. |
| Symbolic links at `data`, swapped folders, partial writes, an existing file with other bytes. | GPT, Gemini | Check every folder from the site root; temporary file and rename; exit 2 on a mismatched or non-regular existing entry. |
| Restore leaves image rows out, so a later pull deletes them from git. | Fable, GPT, Gemini | Image rows are restored by file name; `pull` accepts a value naming a file git holds. |
| `pull` never deletes files, so a removed photo stays published and `check` fails. | Fable, GPT | `pull` removes files no row names; the build copies only named files. |
| `write` on an image collection for a copy whose adapter lacks `files` passes silently. | Fable, Gemini | `check --adapters` reports it, and `plan` and `pull` exit 2. |
| More than 50 documents need several `db_write` calls; one key for all is wrong. | GPT, Fable, Gemini | Batches of 50 with a key per batch; a stopped restore resumes from the same plan. |
| The pull and restore requests lacked the inputs the adapter needs. | Gemini | `images` and `have` on pull; `v`, `record` and `key` on restore. |
| A page could build an image address from a live value. | Fable | `sitesync.js` builds `files/<name>` only from the hash form and shows nothing for an address. |
| Restore could write rows typed into git or from another copy on the same adapter, fill a gap a reader made by deleting, and hide rows behind a per-author count. | Fable (on the owner's decision) | Only rows whose id starts with the copy's name; a reader's rows only where their list is absent; the plan prints every row and the record's `host_id`, and `apply` refuses a changed `host_id`. |
| Rows alone cannot tell an empty list a reader emptied from a lost one; an image `ref` cannot be compared with git's file name without bytes; an ordinary pull answer could pass as a list read; a reader could create an empty list after the plan. (Second round, on the restore read for task 4.2.) | GPT | `list` lines and a `lists` acknowledgement on the last page; a `ref` value stops the collection; rows must match `<copy>:<host_id>` and carry an author id; the digest covers the `list` lines and `apply` accepts only an absent list or one holding exactly the planned rows. A Fable review was asked for and returned nothing. |
| A reader can point a row at an asset someone else uploaded. | GPT | Not resolvable on Claude, which does not record an asset's uploader. The pull request shows each new image to the owner. Stated under Risks. |
| A polyglot file can be opened directly. | GPT | Trailing bytes are cut and parts rebuilt; the live test checks each host's content type. Stated under Risks. |

## Risks / Trade-offs

- [A user-chosen adapter, or an agent misled by reader text in a saved result, can still write elsewhere in the host with a restore tool] → The adapter is the program the user's adapters file names, `tools.restore` holds only `db_write`, every restore call names the record's artifact, and the core's read after the restore catches changes to the restored collection. The adapters guide tells the user to run a restore's write rounds in a session that holds only the restore tools. This change amends the report's statement that no request writes a row into a host's store.
- [A reader points a row at an asset someone else uploaded] → The file is already on the artifact. The pull request shows the image and the row's author, and the owner can refuse it.
- [A file that is also valid HTML or script] → Rebuilding from display parts and cutting trailing bytes removes most such payloads. Pages show images only as `img` sources. Hosts serve files by extension; the live test records each host's content type and `nosniff` header for an uploaded file.
- [A reader removed their whole document, or a host removed a field, on purpose] → The host keeps no mark of a deletion, so the read looks the same as a lost store and the plan lists that reader's rows. The plan prints every row before anyone runs `apply`.
- [Repository growth] → `max_bytes` caps each file at 2 MiB by default, a pull adds at most 64 MiB without a flag, and the owner reviews each pull request that adds files.
- [A forged or edited `claude` row in git is restored into a reader's document] → It reaches `main` only through a reviewed commit, and the plan prints every row it would write. Approving the plan and reviewing the pull request are the only checks against it.

## Migration Plan

Additive. An adapter without `files` or `restore` behaves as before, except that a copy with `write` on an image collection now needs one. A manifest without `image` fields is unchanged. An adapters file without `tools.restore` allows no restore. Rollback is reverting the change; files already in `data/files/` stay valid in git.

## Open Questions

- When the Sites plugin gains a tool that reads a Site's file storage, the ChatGPT adapter can set `files` with the same file lines. That does not change the protocol.
