# Rows in git

Rows that reach git live in `data/<collection>.jsonl` inside the site folder.

## The format

Each line is one row, as compact JSON with its keys sorted. Rows are sorted by origin host, then by the row's id on that host, so the same rows always produce the same file and a git diff shows one line per changed row.

```json
{"author_name":"Imani","created_at":"2026-12-10T14:03:00Z","host":"chatgpt","host_id":"m-17","id":"chatgpt:m-17","text":"Seeds arrive Friday."}
```

| Key | Meaning |
| --- | --- |
| `id` | `<host>:<host_id>`. |
| `host` | The copy the row came from, or `git` for a row written by hand in git. |
| `host_id` | The row's id on that host. |
| `author_id`, `author_name` | Optional. The host's opaque id for the author, and a display name; see [Author names](#author-names). |
| `created_at` | Optional. The time the host recorded, in UTC, such as `2026-12-10T14:03:00Z`. |
| `source_url` | Optional. Where the row can be seen on its host. |

The other keys are the collection's declared fields.

The writer escapes `<`, `>`, `&`, U+2028 and U+2029, so a rows file can be placed inside a page's `<script>` element without closing it.

## How `pull` merges

`sitesync pull --from COPY` reads one host's rows and merges them. With a rows file it reads one collection from that file. Without one it reads, through the copy's [adapter](adapters.md), every collection kept in git whose access on that copy is `write` or `form`, and writes all the rows files together after every collection was read and checked.

The merge works the same way for both:

- The core stamps every row with the host given by `--from`, whatever the row says. A host can only add or change its own rows. Rows written in git and every other host's rows stay as they are, even when another host uses the same id for one of its rows: `claude:r1` and `chatgpt:r1` are different rows.
- `append`: rows git lacks are added. A row already in git is left alone, so pulling twice adds nothing.
- `state`: the host's rows in git are replaced by the rows given, but only when the read says it is complete (`--complete`, or `"complete": true` in the file, or an adapter's last page with `complete: true`). Otherwise nothing changes.
- Removal guard: a complete read that is empty, while git holds rows from that host, stops. So does a read that would remove more than one row and more than half of the host's rows. `--allow-removal` accepts the read.
- Only declared fields are kept. A row that breaks a field's type, length or pattern, or holds a control character, is skipped with the reason. Email addresses in text become `[email removed]`. A field's length and pattern are checked after that change, on the text as it is stored, so a text near its maximum that holds an address can be skipped as too long.
- An author name that breaks the rule in [Author names](#author-names) is dropped, and its row is kept.

A rows file is a JSON list of rows, or an object `{"rows": [...], "complete": true}`. Each row has `id` and the fields; it may have the author, time and source keys. `pull` refuses a rows file for a collection with an `image` field and exits 2, because images arrive only through an adapter.

`pull` writes `data/<collection>.jsonl`, and the image files its rows name in `data/files/`, each through a temporary file and a rename. It refuses to run on the default branch: commit the result on a branch and merge it through a pull request, so a person or CI reviews every row before it reaches the default branch. sitesync finds the default branch from `--default-branch NAME`, or else from `refs/remotes/origin/HEAD`, and refuses when it has neither.

`pull --detailed-exitcode` tells a schedule what happened. It exits 0 when it changed no file and 3 when it changed at least one, in both cases only when every collection's read was complete and no row was skipped for its schema. Otherwise it exits 1, even when it wrote rows. Exit 2, an error, and exit 4, a work order for an agent, keep their meaning. `pull` writes no time of its own into any file, so the same host rows pulled from the same commit give the same files on any day. [Pull rows on a schedule](data-sync.md) uses these statuses to push a branch and open a pull request.

### Author names

`author_id` is the only identity a row carries: the adapter takes it from the host, never from the row. `author_name` is display text that the reader or the host chose, and any reader can choose another reader's name. Show it as text, never as markup, and never use it to decide who wrote a row.

`pull` keeps an author name only when, with white space trimmed from each end, it has at most 100 characters (Unicode code points) and holds no control character (tab and newline included), no bidirectional formatting character, no line or paragraph separator (U+2028, U+2029), no invisible U+200B, U+2060 or U+FEFF, and no email address. Otherwise it drops the name and keeps the row. `check` reports a row in `data/` whose name breaks this rule; remove or shorten the name in git.

`pull` keeps an `author_id` only when, with white space trimmed from each end, it is 1 to 128 ASCII letters, digits, `_` or `-`. Otherwise it drops the id and keeps the row, so an id such as `../admin` never reaches git. `check` reports a row in `data/` whose author id breaks this rule, including one with white space at either end, because git holds the trimmed form.

A name reaches the rows file, the repository's history and every copy that shows the collection, so a page that asks for a name should say so. An `append` pull leaves a row git already holds alone, so a name added or changed on the host later does not reach that row.

### Image values

A field of type `image` holds the name of a file in the site's `data/files/` folder: the file's SHA-256 as 64 lowercase hexadecimal digits, a dot, and `png`, `jpg`, `gif` or `webp`, such as `9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08.png`. Through an adapter, a pulled value is the host's id for the upload, its `ref`, and `pull` replaces it with the name of the file it writes from the file line the adapter sent with that `ref`. `pull` also keeps a value that already names a file in `data/files/`, and an `append` row git already holds. It skips any other row and says why, such as a `ref` with no file, a file over the field's `max_bytes`, a path or an address. In a `state` collection, git's version of a skipped row stays.

`pull` writes the files the merged rows name before it writes the rows files, and writes none when the removal guard or another refusal stops the pull. After the rows files, it removes each file in `data/files/` that no row in the site names; git's history keeps it.

`check` reports a row in `data/` whose value has another form, or whose file is missing, is a folder or is a symbolic link.

A site whose manifest names a `media` store keeps the files in that store instead, under the same names, and writes nothing to `data/files/`. [The media store](media-store.md) describes how `pull` stores each file and reads it back before it writes a row.

One `pull` adds at most 200 new files and 64 MiB of files, counted as the adapter sent them. `--allow-large-files` accepts more.

`mise run site:build` copies each file that a row in the site's `data/` names into the build's `files/` folder, and leaves out `data/files/`. A page turns a value into an image address with `site.imageSource(value, upload)`, described in [Host abilities](abilities.md#the-browser-api).

## Removed rows

To remove a row for good, such as a message a reader asked to have erased, replace its line with a tombstone: a line holding only the row's `id`, `host` and `host_id`, and `"removed": true`.

```json
{"host":"claude","host_id":"r1-m2","id":"claude:r1-m2","removed":true}
```

- `pull`, through an adapter or from a rows file, never adds or replaces a row whose id has a tombstone, keeps the tombstone, and says how many rows it left out. A complete read of a `state` collection that no longer holds the row keeps the tombstone too, and the removal guard does not count it.
- `plan --restore` never plans a tombstoned row. A host row with a tombstone counts as a row git holds, so it stops neither the restore of the other rows nor, in a `state` collection, the rule that the host holds none.
- `check` reports a tombstone with any other key, and an id held by both a tombstone and a row.
- A collection that declares a field named `removed`, as a site written before tombstones may, has no tombstones: `"removed": true` is that field's value, and every line is a row. The migration check reads the rows at `REV` with the manifest at `REV` when the checkout holds it there.

A tombstone keeps the row out of git and out of every copy published from git. The row stays on its host until someone removes it there.

## Schema numbers and migrations

The manifest's `schema` says which shape the rows follow; it is 1 when absent. The stored rows' number is in `sitesync-data.json` beside `sitesync.json`, holding exactly `{"schema":2,"v":1}`; a site without the file is at schema 1. A site whose manifest says `data` keeps the number in its data root's `sitesync-data.json` instead, beside `id`. `check` reports a problem, and `pull`, `plan` and `apply` exit 2 and write nothing, when the two numbers differ, and say which is behind.

To change the shape of the rows:

1. On a branch, raise `schema` in the manifest by one and change its collections and fields.
2. Rewrite the rows files with any tool you like, and raise `schema` in `sitesync-data.json` in the same commit.
3. Run `sitesync check --migrated-from REV`, where `REV` is the commit before the migration, such as `main`.

A site whose manifest says `data` keeps the manifest and `sitesync-data.json` in two repositories, so its migration is two commits, one in each; [Change the shape of the rows](data-repository.md#change-the-shape-of-the-rows) gives the steps.

The migration check compares the rows and `sitesync-data.json` at `REV` with the working files, writes nothing, and exits 1 when it finds a problem:

- the schema went up by anything other than one;
- a row at `REV` is missing now, unless `--allow-removal` is given; a row replaced by a tombstone counts as missing;
- a row or tombstone is present now that `REV` lacks, so a changed id shows as one row missing and one added;
- a tombstone at `REV` is missing now, whatever flags are given;
- a row's `author_id`, `author_name`, `created_at` or `source_url` changed;
- a field held a value at `REV` and holds none now, unless `--retire COLLECTION.FIELD` names it;
- the working files break the manifest, as plain `check` reports.

It prints, for each collection, how many rows changed, and for each retired field how many rows held a value. For a site with `data` it names the missing, added and changed rows only with `--show-ids`. A rename such as `note` to `comment` passes with `--retire messages.note`.

### Rows written by an older page

After a migration, a host still holds rows in the old shape, and its page writes the old shape until the copy is published again. A page built with `site/shared/sitesync.js` stores the manifest's schema with every row: `site.storedRow(collection, values)` returns the declared fields and `_schema`, a key no field can take, so a field named `schema` keeps its value. An adapter whose `describe` says `row_schema: true` sends that number with each pulled row, and a row without one was written under schema 1.

A restore to an adapter that says `row_schema: true` sends the manifest's schema with the rows, and the host stores it with each restored row.

`pull` leaves a row whose schema differs from the manifest's whole, lower or higher: an `append` row git already holds stays unchanged; any other such row is skipped and counted under its schema number; and in a `state` collection git's row for that id stays. No field is dropped from a skipped row. To bring a skipped row in, write it into a rows file in the current shape and pull that file with `pull --from COPY FILE`; later pulls through the adapter leave it unchanged.

Once `schema` is above 1, `check --adapters` reports, and `plan` and `pull` refuse, a copy with `write` or `form` access to a collection kept in git whose adapter does not say `row_schema: true`.

## Rows written in git

A row with host `git` is one a person wrote in git, such as a demo's starting content. `check` accepts it when its fields keep the rules. `pull --from git` is refused: those rows change only through commits.
