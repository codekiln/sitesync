# A data repository

A site can keep its rows in a git repository of their own, apart from the site's code. The rows can then be private, reviewed and backed up on their own, and reach a published build only for the collections the owner chooses.

## Give the data root and a state folder

A manifest opts in with an opaque id that the owner makes up once, 16 to 64 lowercase letters and digits:

```json
{
  "site": "recipes",
  "data": {"id": "k7q2m9x4c1v8b3n6"},
  "copies": ["claude", "pages"],
  "collections": { "...": "..." }
}
```

The id names no repository and no address. sitesync takes the rows only from the folder given with `--data DIR`, in a checkout of the data repository. That folder holds `sitesync-data.json`, with the same id, beside `data/`:

```text
recipes-data/            a checkout of the data repository
  recipes/               the data root, given with --data
    sitesync-data.json   {"v": 1, "id": "k7q2m9x4c1v8b3n6", "schema": 1}
    data/
      recipes.jsonl
      notes.jsonl
      files/             uploaded images, for a site without a media store
```

`pull`, `plan`, `apply` and `export` also need `--state DIR`, a folder outside both checkouts. It holds records, plans, work orders and the export, which can repeat a private row. The reconciler, which publishes each merge on a schedule, also keeps each copy's record in the data repository; see [Deploy each merge to every copy](reconcile.md#a-site-whose-rows-live-in-a-data-repository).

## Private and published collections

A collection of a site with `data` is private unless it says `"publish": true`:

```json
"collections": {
  "recipes": {
    "kind": "append", "reach": "git", "publish": true,
    "fields": {"title": {"type": "text"}, "photo": {"type": "image"}},
    "on": {"claude": "write", "pages": {"none": true, "reason": "Pages is read-only."}}
  },
  "notes": {
    "kind": "append", "reach": "git",
    "fields": {"text": {"type": "text"}},
    "on": {"claude": "write", "pages": {"none": true, "reason": "Notes are private."}}
  }
}
```

Here `recipes` is published and `notes` stays private: no build sees a row of `notes`, even though readers write notes on the Claude copy and `pull` brings them into the data repository.

`check` refuses `publish` in a site without `data`, because such a site keeps its rows beside its code, and every build already reads them.

## The export and the build

A build of a site with `data` reads rows and uploads only from an export. Write it before each build:

```sh
sitesync export site/recipes --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
mise run site:build --site site/recipes --copy claude \
  --out ~/.local/state/sitesync/recipes/dist --export ~/.local/state/sitesync/recipes/export
sitesync plan site/recipes --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
```

`sitesync export` replaces `<state>/export/` with:

| Path | What it holds |
| --- | --- |
| `data/<collection>.jsonl` | Each published collection's rows, without [tombstones](rows.md#removed-rows). |
| `files/<sha256>.<ext>` | Each upload those rows name, checked against its name. |

A published row goes into the export whole, with the author metadata `pull` keeps on it: `author_id`, `author_name`, `created_at` and `source_url`. A build can show all of them, so publish a collection only when its readers' names and ids may be public too.

The uploads come from the verified media folder, `<state>/media/`, for a site with a [media store](media-store.md), and from the data root's `data/files/` for a site without one. A file that only a private row names stays out, and so does a file whose row is gone. `export` removes the earlier export before it starts, so a failed export leaves none, and a build or a `plan` after it fails rather than read old rows:

- When a published rows file cannot be read, or holds a row that `check` would report, such as a key the manifest does not declare, a value that breaks its field, or a row whose id a tombstone also holds, `export` names the collection and how many rows, prints none of them, and exits 2. Run `sitesync check` to see the rows.
- When a published row names an upload that is missing or does not hash to its name, `export` names the file and exits 1.

A private collection's rows are not read.

`mise run site:build --export DIR` copies the export's rows files and uploads into the build and reads nothing else for data: not the data root, and not a `data/` folder in the site folder. The build of a site with `data` fails without `--export`, and `--export` is refused for a site without `data`.

`plan` computes the export again from the rows at the data checkout's commit, which must be clean on its default branch, and exits 2 when `<state>/export/` is missing or differs from it, such as after a pulled row was merged. Run `sitesync export` and build again. `apply` makes the same check before it publishes. `plan --restore` needs no export, because it publishes no build.

### A build of your own

sitesync does not run your build and cannot stop it from opening a folder. If your site has its own build, give it the export folder as its only data input, and run it where the data root is absent, such as a CI job that receives only the export.

## Removed rows and migrations

The rows files in a data root follow the same rules as rows beside the code. To remove a row for good, replace its line with a tombstone, as [Removed rows](rows.md#removed-rows) describes. `pull`, `plan --restore` and a backup keep the tombstone, and no command brings the row back.

### Change the shape of the rows

For a site with `data`, the manifest is in the site's repository and `sitesync-data.json` is in the data repository, so a migration is two commits, one in each repository. [Schema numbers and migrations](rows.md#schema-numbers-and-migrations) gives the rules the check applies.

1. Pause scheduled pulls of the data repository until both commits are merged. While the two schema numbers differ, `check` reports a problem and `pull`, `plan` and `apply` refuse, each saying which side is behind, so a scheduled pull would only fail.

2. In the data checkout, on a branch, rewrite the rows files and raise `schema` in `sitesync-data.json` by one, together in one commit.

3. In the site's checkout, on a branch, raise `schema` in `sitesync.json` by one and change the collections and fields, in a commit of its own.

4. With both branches checked out, check the rewritten rows from the site's checkout. `REV` is a commit of the data checkout from before the migration, such as its default branch:

   ```sh
   sitesync check site/recipes --data ~/src/recipes-data/recipes --migrated-from main
   ```

5. Merge both pull requests, then resume the scheduled pulls. Each plan records the site's commit and the data checkout's commit (`data_commit`), and a copy's record keeps `data_commit`, so every publish names the pair of commits it was made from.

`backup --verify` reports a backup whose schema differs from the manifest's.

## Back up and restore

A backup is one plain folder that holds a site's rows and every upload they name. It needs neither the data repository's remote nor the media store, so the site can be put back when both are gone. sitesync checks a backup before anyone relies on it, and puts a site back from it with the same row ids.

The commands below use made-up paths: the site in `site/recipes`, its data root in `~/src/recipes-data/recipes`, its state folder in `~/.local/state/sitesync/recipes`, and the adapters file in `~/.config/sitesync/adapters.json`, which sitesync finds without a flag.

### Write a backup

Bring every upload into the verified media folder, then write the backup into a folder that does not exist yet, outside both checkouts:

```sh
sitesync media fetch site/recipes \
  --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
sitesync backup site/recipes --out ~/backups/recipes-1 \
  --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
```

The backup folder holds:

| Path | What it holds |
| --- | --- |
| `sitesync-data.json` | The data root's file, as committed. |
| `data/<collection>.jsonl` | Each rows file, as committed, tombstones included. |
| `media/<sha256>.<ext>` | Every upload a row names, published or private, for a site with a [media store](media-store.md). |
| `data/files/<sha256>.<ext>` | Every upload a row names, for a site without a media store. |

The folder and its files are readable only by their owner, because they hold private rows. The backup holds no time, no credential and no file of the state folder, so the same data commit always gives the same folder.

`backup` holds the data checkout's write lock while it runs, so no `pull` writes in between, and it copies the rows of one commit: it writes nothing and exits 2 when the data checkout, its rows files or the site's commit changed while it ran.

`backup --out` writes nothing and exits 1 when the data root fails `sitesync check`, or when an upload a row names is missing from the verified media folder or does not hash to its name; run `media fetch` and try again. It exits 2 when the folder exists, lies inside either checkout, or when the data checkout has uncommitted changes to its rows.

### Keep checksums beside the backup

`backup --verify` checks each row and file against the manifest, so it cannot notice a valid row that went missing: the rows that are left still keep every rule. Right after writing the backup, list a SHA-256 checksum of every file in it, in the standard format of `sha256sum`, and keep that list apart from the backup, such as on other storage:

```sh
cd ~/backups/recipes-1
find . -type f | LC_ALL=C sort | xargs sha256sum > ~/backups/recipes-1.SHA256SUMS
```

On macOS, use `shasum -a 256` in place of `sha256sum`.

### Check a backup

Check a backup before you rely on it, such as after copying it to other storage and back. Run both checks:

```sh
sitesync backup site/recipes --verify ~/backups/recipes-1
cd ~/backups/recipes-1 && sha256sum -c ~/backups/recipes-1.SHA256SUMS
```

`--verify` needs only the site folder and the backup. It reads the backup and writes nothing. It exits 1, and names what it found, for a data id that differs from the manifest's, a row that breaks the manifest, a named upload that is missing or whose content does not hash to its name, an entry that is a link or not a regular file, and a file no row names.

`sha256sum -c` reports each file whose content changed or that is missing since you listed the checksums, such as a rows file that lost a valid row. It does not report a file added since, which `--verify` does.

### Restore from a backup

To put a site back when its data checkout, its media store and its copy's host are all lost:

1. Check the backup with `sitesync backup --verify` and its checksums, as [Check a backup](#check-a-backup) describes.

2. Make a data checkout, such as a clone of a new, empty repository, and a branch in it:

   ```sh
   git -C ~/src/recipes-data switch -c restore
   ```

3. Copy the backup's `sitesync-data.json` and `data/` into the data root, commit, and check:

   ```sh
   mkdir ~/src/recipes-data/recipes
   cp ~/backups/recipes-1/sitesync-data.json ~/src/recipes-data/recipes/
   cp -R ~/backups/recipes-1/data ~/src/recipes-data/recipes/
   git -C ~/src/recipes-data add recipes
   git -C ~/src/recipes-data commit -m "restore rows from a backup"
   sitesync check site/recipes --data ~/src/recipes-data/recipes
   ```

4. Fill the store from the backup. `media push` checks each file against its name and its type's rules, sends it, and reads it back:

   ```sh
   sitesync media push site/recipes --from ~/backups/recipes-1/media \
     --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
   ```

5. Move the data repository's default branch to the restored rows. `plan` and `apply` need the data checkout on its default branch, which sitesync reads from `refs/remotes/origin/HEAD`:

   ```sh
   git -C ~/src/recipes-data switch main
   git -C ~/src/recipes-data merge --ff-only restore
   ```

   In a checkout without `refs/remotes/origin/HEAD`, such as a new repository with no remote yet, add `--data-default-branch main` to each `plan` and `apply` below.

6. Give the copy a record again. When the reconciler deployed the copy, its record is in the data repository, and the next run copies it into the new state folder. Otherwise the record was in the lost state folder, and `plan --restore` refuses a copy without one, because it names the host to restore to. Publish the copy again as [The export and the build](#the-export-and-the-build) describes: `sitesync export`, the build, then `sitesync plan` and `sitesync apply`, each with `--data` and `--state`. `apply` writes the new record. When the copy's host still shows its build, `plan` plans only a record step.

7. Put the readers' rows back on the copy's host, as [Restore a copy's rows](adapters.md#restore-a-copys-rows) describes. sitesync reads the adapters file from `~/.config/sitesync/adapters.json`; give `--adapters FILE` to `media`, `plan` and `apply` when yours is elsewhere:

   ```sh
   sitesync plan site/recipes --restore claude \
     --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
   sitesync apply ~/.local/state/sitesync/recipes/plan.json \
     --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
   ```

8. Confirm that nothing is left to do: `sitesync media check` reports no file missing, `sitesync media fetch --fresh` reports none failed, a second `plan --restore` has no step, and a `pull` on a branch of the data checkout changes no rows file. A new `sitesync backup --out` holds the same files as the backup you started from.

Every row keeps its id, because ids come from the rows files. A row with a tombstone stays removed: `pull` and `plan --restore` never bring it back.

The test `site_is_restored_from_a_backup_into_empty_targets` in `crates/sitesync/tests/backup.rs` runs these steps with made-up rows, a fake store and a fake host, after deleting the original data checkout, store, state folder and host. It checks that `plan --restore` refuses the copy until it has a record, then writes the record directly in place of publishing the copy again. Run it with `cargo test -p sitesync --test backup`. `mise run drill:backup` installs sitesync into a new folder under `~/.cache/sitesync/` and runs the same tests against that copy.

## Rehearse the split with a made-up messenger garden

The fixture `crates/sitesync/tests/fixtures/messenger-garden` is a site and a data root for a messenger that keeps a knowledge garden. It holds no real person or conversation. The `pages` collection is published and holds a tree of pages named by `namespace`, such as `Garden/Agents/Messenger`. The `threads` and `messages` collections are private because they do not say `publish`. A thread names its page in `page`, and a message names its thread in `thread` and, for a reply, its parent in `parent`, each by `host_id`. A page's id is its `host_id`, separate from its `namespace`, so a rename could keep the id and the threads that name it. No test renames a page yet.

Run the rehearsal with `cargo test -p sitesync --test messenger_garden`. Each test builds an app repository and a data repository in separate folders, then runs `check`, `export`, `backup` and `backup --verify`. The restore test copies the backup's files into an empty data repository by hand, as [Restore from a backup](#restore-from-a-backup) steps 2 and 3 describe, then runs `check`, `backup` and `export` on it. The tests check that:

- the export holds only `pages`, and no private value reaches the export, the app repository's files or history, or the output of `export`, `backup` and `backup --verify` in the first three tests;
- a restored data repository gives a backup with the same bytes, and the same export, as the original;
- a data root with another id is refused.

The test file also contains a Markdown writer, used only by the tests, that writes the garden as Obsidian-style Markdown from the backup folder: one file per page at its namespace, links to each page's parent and children, and each thread with replies nested under the message they answer. A removed message does not appear. Built from the export instead, the Markdown holds the public pages and no discussion.

### Gaps this rehearsal shows

- `sitesync` has no Markdown export. The writer is test code that reads the documented backup folder. A command of its own, or a published schema for page, thread and message links, is a decision for a later change.
- sitesync stores each collection as rows. The links above are plain text fields that `check` does not follow, so a thread can name a page that is missing.
- The test does not restore readers' rows to a host. The test `site_is_restored_from_a_backup_into_empty_targets` covers that step with a fake host, and the garden's `plan --restore` would use the same path.

## Recovery

Each loss below is repaired with commands sitesync already has, and every row keeps its id.

| What was lost | What remains | How it comes back |
| --- | --- | --- |
| The data checkout | The data repository's remote, or another clone | `git clone`, then `sitesync check --data DIR` |
| The bucket, or objects in it | A copy of the verified media folder, or a second store | `sitesync media push --from DIR`, then `sitesync media check` |
| An object's content | The verified media folder, and the object's earlier version | `sitesync media push --repair`; see [Recover an object](media-store.md#recover-an-object) |
| The data repository and the bucket | A backup folder | [Restore from a backup](#restore-from-a-backup) |
| A host's rows | The data repository | `sitesync plan --restore COPY` and `apply`, for an adapter that restores |
| The verified media folder | The store | `sitesync media fetch` |

## What each host can give back

A backup holds only what reached the data repository, so pull a copy's rows while its host still holds them. Hosts differ in what they give back:

- **A Claude artifact** gives back every row and upload a pull reads, and its rows can be restored with `plan --restore`.
- **A ChatGPT Site** is read 25 rows at a time, with no snapshot across pages, and the Sites plugin reads at most 10,025 rows of a table. A `state` collection is replaced only when the whole table fits in one page. The plugin has no tool that writes a row or exports a file, so no row can be restored to a ChatGPT Site and no upload can be pulled from one. [The ChatGPT Sites adapter](adapters.md) describes the reads.
- **GitHub Pages** serves no rows of its own; rows sent through its issue forms are pulled from the issues.

### What a backup holds from a ChatGPT Site

`sitesync backup` copies one commit of the data checkout and the uploads its rows name, and `backup --verify` checks that folder. Neither reads a host. Whether git holds every row the Site holds is a separate question, which only the last `pull` answers.

**Only the rows table can be read.** `pull --from chatgpt` reads one D1 table with the seven columns in [The rows table](adapters.md#the-rows-table). A table the Site already uses with other columns cannot be pulled, so its rows cannot reach a backup. A D1 view is unsupported until a live check records whether the Sites tools read one. Uploads the Site keeps in its own storage cannot be pulled either, so a backup never holds them.

**A shortened page stops the pull.** The Sites plugin may shorten a long value before the agent sees it. When a `read_database_table_rows` result's `model_projection` has `truncated` other than `false`, or `truncated_values`, `omitted_columns` or `omitted_rows` other than `0`, the adapter refuses the whole page, even a page of one row. The pull then stops with an error before it writes any rows file. sitesync has no other way to read the full value, so keep each field short in the Site's Worker.

**A backup does not record whether the last pull was complete.** A pull that reads only part of an `append` collection, such as a table past the plugin's 10,025 rows or one with a skipped row, still writes the rows it read, and with `--detailed-exitcode` exits 1. A backup of that commit looks the same as a backup after a complete read. Before you write a backup you mean to rely on, run `sitesync pull --from chatgpt --detailed-exitcode`, and write the backup only after it exits 0 or 3.

**The backup holds each row as the pull cleaned it, not as the Site stored it.** A row's text passes through three steps:

| Step | Where | What it does to the text |
| --- | --- | --- |
| The agent saves the tool's result | The work order's folder, `<state>/work/<id>/` | Keeps the raw result the Sites plugin returned. |
| The adapter reads the page | `crates/sitesync-chatgpt/src/rows.rs` | Reads `data` with the strict JSON reader and passes each field's text on unchanged, at full length. A row whose `data` is not an object of text, whole numbers, true, false or null is skipped. |
| The core merges the rows | `crates/sitesync-sdk/src/merge.rs`, `clean` | Trims spaces at the start and end of each text, masks email addresses, and keeps only the fields the manifest declares. It skips a row whose text holds a control character, is longer than the field's `max`, or does not match the field's `pattern`. |

The rows file `pull` writes, and so the backup, holds the result of the last step.

## Move an existing site into a data repository

To move a site's rows:

1. Create the data repository and, in it, a data root folder holding `sitesync-data.json` with a new id: `{"v": 1, "id": "k7q2m9x4c1v8b3n6", "schema": 1}`, with an id of your own.
2. Move the site's `data/*.jsonl` files into the data root's `data/` unchanged, and commit.
3. Add `"data": {"id": "k7q2m9x4c1v8b3n6"}` to the manifest, add `"publish": true` to each collection a build should see, and remove `data/` from the site folder.
4. Run `sitesync check site/recipes --data ~/src/recipes-data/recipes`. The rows keep their ids, and the next pull writes no change for rows the host still holds.

To move its images into a media store, add `"media": {"store": "photos"}` to the manifest and a `stores` entry to the adapters file, as [The media store](media-store.md) describes, then:

```sh
sitesync media push site/recipes --from ~/src/recipes-data/recipes/data/files \
  --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
sitesync media check site/recipes \
  --data ~/src/recipes-data/recipes --state ~/.local/state/sitesync/recipes
```

Then remove `data/files/` in a commit. Git history keeps the old files; rewriting history to drop them is your choice.

To go back, remove the manifest keys and move the files back. Rows and upload values are the same in both layouts.

## Install a sitesync that has `backup`

No published release holds `sitesync backup` yet. Until one does, install the program from a checkout of this repository, and check that it has the command:

```sh
cargo install --locked --path crates/sitesync --bin sitesync --root ~/.local/sitesync
~/.local/sitesync/bin/sitesync help backup
```

`--bin sitesync` installs only the `sitesync` program, not the test programs that share its package. `cargo install` replaces a `sitesync` of another version already in that folder, so give a folder that holds only programs you install this way. A site with a media store also needs its store program; install `sitesync-s3` the same way, on its own:

```sh
cargo install --locked --path crates/sitesync-s3 --bin sitesync-s3 --root ~/.local/sitesync
```

Once a release holds the command, pin it as [Install a release with mise](releases.md#install-a-release-with-mise) describes, and check the download as [Download and check an archive](releases.md#download-and-check-an-archive) describes. The maintainer cuts that release with the steps in [Cut a release](releases.md#cut-a-release).
