# Design

## Context

proposal.md gives the reasons for the change. These facts shape the design:

- The core runs `git` only to ask local questions: the top-level folder, `HEAD`, the branch, the default branch and the changed files. It never fetches or pushes. Cloning a data repository and pushing a branch stay with the person, or with the schedule that runs sitesync.
- `--state DIR` already keeps records, plans, work orders and the publish stage outside the checkout. The core refuses a state folder that is relative, behind a symbolic link, inside the site's working tree, or writable by another user.
- The user's adapters file, outside every repository, chooses which program runs for a copy and what environment it sees. A pull request can change what is published and never which program runs.
- The code for `add-uploads-and-restore` is in the repository except for the Claude adapter's reading of uploads and the live run, and that change is not archived. The core already checks an uploaded image by its leading signature, rebuilds it from its display parts, names it `<sha256>.<ext>` and writes it to `data/files/`. The build copies the files rows name into each copy's `files/` folder.
- Today `pull` prints the reason for each skipped row, `plan --restore` prints every row it would write, and a work order holds raw tool results that include readers' rows. A site whose rows are in the same public repository loses nothing by that. A site with private rows does.
- An `append` pull adds every row git lacks. A row the owner removes from git by hand therefore comes back at the next pull while the host still holds it.
- What each host can give back limits what a backup can rely on. The ChatGPT Sites adapter reads a Site's D1 table 25 rows at a time, the Sites plugin reads at most 10,025 rows of a table, and the pages are read one after another with no snapshot, so a `state` collection is replaced only when the whole table fits in one page. The plugin has no tool that writes a row with SQL, so no row can be restored to a ChatGPT copy, and no tool that reads the table from a cursor or exports a file, so no upload can be pulled from one. A Claude artifact's rows and uploads can be read in full, and its rows can be restored. Rows have to be pulled into git while the host still holds them; the data repository is the only place a full copy exists.

## Goals / Non-Goals

**Goals:**

- A site's rows live in a repository separate from its code, which can be private. The public manifest says nothing that identifies it.
- Private rows stay out of terminals, logs, the app checkout and published builds unless the owner asks for each.
- An uploaded file is kept in object storage under the name its row holds, and no upload enters git or Git LFS. A row names a file only after the store has given back the same content.
- A lost bucket, a damaged object, a lost host store or a lost checkout can be put back from what remains, with the same row ids, and a test shows it with made-up data and empty targets.
- A manifest can change the shape of its rows, and a check shows that the rewritten rows lost nothing the owner did not name.
- A schedule can run a pull unattended and leave a branch for review.

**Non-Goals:**

- Fetching, pushing or cloning from the core, and opening a pull request.
- Removing objects from a store.
- Rewriting rows for the owner. sitesync checks a migration's result.
- Restoring rows to a ChatGPT copy or pulling uploads from one, for the reasons under Context.
- A run against a real bucket. This change creates no bucket and no key, and adds no live test.
- Proving what a storage key may reach. The S3 interface has no request that reports it.

## Decisions

### The manifest holds an opaque id; the person gives the data folder

`"data": {"id": "k7q2m9x4c1v8b3n6"}` in the manifest says the rows live in another repository. The id is 16 to 64 lowercase letters and digits that the owner makes up once. It names no repository, owner or host, so a public manifest gives away nothing about a private one.

`--data DIR` gives the data root: an absolute folder in a checkout of the data repository. The folder is trusted because the person, or their schedule, names it on the command line; nothing in either repository can choose it. The core refuses a `DIR` that is relative, passes through a symbolic link, lies outside a git working tree, lies inside the site's working tree, or that another user can write.

The data root holds `sitesync-data.json`, with exactly `v`, `id` and `schema`, beside the `data/` folder. The file sits outside `data/`, where readers' rows are written, so no pull can change it. The core refuses a data root whose `id` differs from the manifest's. That comparison catches a wrong folder; it is the `--data` argument that carries the trust. A data repository can hold several sites' data roots.

- Alternative: name the repository in the manifest, as issue #182's example does. Rejected: the manifest is public and the repository may be private.
- Alternative: map the id to a folder in the adapters file. Rejected: `--data` is explicit on every command, matches `--state`, and a work order records it, so `resume` needs no flag.
- Alternative: compare the checkout's `origin` address with a configured one. Rejected: one repository has several address forms, and a checkout may have no remote.

### `--state` stays a separate folder, and a site with `data` needs it

`--state` holds what sitesync writes about publishing: records, plans, work orders with their saved tool results, and the publish stage. `--data` holds what readers wrote. A restore plan and a work order both hold rows. So a site with `data` runs `pull`, `plan`, `apply` and the `media` commands only with `--state`, and the core refuses a state folder inside either checkout. With both flags, the app checkout holds code, the data checkout holds rows, and the state folder holds the working files that can name a private copy or repeat a private row. The verified media folder, described below, is `<state>/media/`.

### Private rows are not printed and not published unless asked

For a site with `data`:

- `pull`, `check`, `plan` and `apply` print counts: how many rows of each collection were added, skipped or planned, and for which rule. A row's id can hold text a reader chose, so ids are printed only with `--show-ids`, and rows only with `--show-rows`, for a person at their own terminal.
- The core prints no text that an adapter or a store program wrote, neither its standard error nor the `error` of an answer. It prints which program failed and how, and saves the text in a file under the state folder, which it names.
- A collection's rows can enter a build only when the collection says `"publish": true`. The key is allowed only with `data` and is false when absent.
- The build's only data input is an export folder. `sitesync export` writes `<state>/export/`: the rows files of the published collections, without tombstones, and under `files/` the uploads those rows name, taken from the verified media folder. The reference build reads rows and uploads from that folder alone, and is never given the data root. `plan` writes the export again from the data checkout's commit and refuses when the folder on disk differs, so a build cannot be planned against an export from other rows.
- The example scheduled workflow prints only what `pull` prints by default, uploads no artifact, and keeps its state folder in the runner's temporary folder.

A site without `data` prints and publishes as it does today, because its rows are already in the repository that holds its code.

- Alternative: publish every collection of a data repository, as a site without `data` does. Rejected: a person who moves rows to a private repository expects them to stay private until they say otherwise.
- Alternative: let the build read the data root, and have `plan` search the build for private rows. Rejected: a search finds a row only in the form it was stored, so it cannot show that a row is absent. Handing the build only the selected rows needs no search.

### Both checkouts are named in every plan and work order

`pull` writes rows, so it refuses the default branch of the data checkout; the app checkout's branch does not matter to it. The data checkout's default branch comes from `--data-default-branch`, or else from its `refs/remotes/origin/HEAD`.

`plan` records the app commit and the data checkout's commit. `apply` refuses the plan unless the data checkout is on its default branch, at that commit, with no changes, and the app checkout passes the checks it passes today. A copy's record gains `data_commit`.

A work order records the app commit, the data root, and the data checkout's branch and commit. `resume` refuses the order when any of them changed.

`pull` reads each rows file once at its start and notes its hash. Before it writes, it checks that the data checkout's branch and commit are the ones it started with, and that each rows file it is about to replace still has the hash it read. A second pull, an editor or a `git checkout` that changed a file in between stops the pull with nothing written. `pull` also refuses to start when a rows file it would write has uncommitted changes, unless given `--allow-dirty`, which exists so that pulls from several copies can share one commit.

### A removal by the owner is written down as a tombstone

A tombstone is a line in a rows file that holds only `id`, `host`, `host_id` and `"removed": true`. The owner writes one in place of a row they remove, such as a message a reader asked to have erased. A collection that declares a field named `removed`, as a site written before tombstones may, has no tombstones: there `"removed": true` is the field's value, and `check`, `pull`, `plan --restore` and `check --migrated-from` treat every line as a row. Refusing the field instead would break such a site.

- `pull` never adds or replaces a row whose id has a tombstone, and says how many it left out.
- `pull` from a rows file follows the same rule, so a hand-made file cannot bring the row back either.
- `plan --restore` never plans a tombstoned row, and counts a host row with a tombstone as one git already holds, so the tombstone does not stop a restore of the other rows.
- `sitesync export` leaves tombstones out, so no build sees one.
- `check` accepts a tombstone, and reports one that holds any other key or shares its id with a row.
- `check --migrated-from` reports a tombstone that the earlier commit holds and the working files lack, whatever flags are given.

This separates the three ways a row can be absent from a read. A row the reader removed from a `state` collection is gone from a complete read, and the pull removes it, within the removal guard. A row missing from an incomplete read, or from a paged read that has no snapshot, removes nothing, as today. A row the owner removed stays removed because the rows file says so.

- Alternative: a separate file of removed ids. Rejected: a tombstone in the rows file sorts into the removed row's place, so the git diff of a removal is one changed line, and no new file format is needed.

### A migration is a rewritten rows file that `check` compares with the one before

The manifest's `schema` is a positive integer, 1 when absent. The data root's `sitesync-data.json` holds the schema of the rows as stored. A site without `data` keeps that file in the site folder once its schema passes 1. `check`, `pull`, `plan` and `apply` refuse when the two numbers differ, and say which side is behind.

To change the shape of the rows, the owner raises `schema` in the manifest, rewrites the rows files on a branch of the data checkout by any means they like, and raises the number in `sitesync-data.json` in the same commit. The rows files stay ordinary rows files, checked against the manifest's collections and fields as always. sitesync adds one check:

`sitesync check --data DIR --migrated-from REV` compares the data root at commit `REV` of the data checkout with the working files, and reports a problem when:

- the schema number went up by anything other than 1;
- a row at `REV` is missing now, unless `--allow-removal` is given;
- a row or a tombstone is present now that `REV` lacks;
- a row's `id`, `host`, `host_id`, author keys, time or source address changed;
- a field that held a value at `REV` is in no row now, unless `--retire COLLECTION.FIELD` names it.

It prints, for each collection, how many rows changed and how many values each retired field held. The check writes nothing. A data repository's own CI can run it on every pull request that changes `sitesync-data.json`.

- Alternative: migration files with steps such as rename and drop, applied by `sitesync migrate`. Rejected: it is a second way to describe a schema beside the manifest, and a small step language grows. The owner's own tool can do any rewrite; what sitesync can add is proof that nothing was lost.
- Alternative: keep each schema's rows side by side, such as `data/v2/`. Rejected: git history already keeps the earlier rows, and `--migrated-from` reads them from it.

### A pulled row says which schema wrote it

After a migration, a host's store still holds rows in the old shape, and its page writes the old shape until the copy is published again. Checking an old row against the new manifest would drop the fields the manifest no longer declares, with no report.

A page built with `site/shared/sitesync.js` stores the manifest's `schema` with each row it writes, under `_schema` in a row whose fields sit beside it, such as a Claude reader's document: no field name can start with `_`, so a collection with a field named `schema` keeps it. An adapter whose `describe` says `row_schema: true` passes that number on each pulled row as `schema`. A row without one was written under schema 1. A `restore` request to such an adapter carries the manifest's `schema`, and the adapter stores it with each restored row, so a restored row is read as written in the current shape.

`pull` handles a row whose schema differs from the manifest's this way, at every schema number: it leaves an `append` row git already holds alone, as today; it skips any other such row, counts it under its schema number, and in a `state` collection keeps git's row for that id. A site at schema 1 therefore skips a row that says schema 2, which a newer page wrote. No field is dropped from a skipped row and no earlier migration is applied to it. The row stays on its host. The owner brings a skipped row in by writing it into a rows file in the new shape and pulling that file, which is the existing route for a rows file.

`plan`, `pull` and `check --adapters` refuse a copy with `write` or `form` access whose adapter does not say `row_schema: true` once the manifest's `schema` is above 1.

The number comes from the page, so a reader can send any number. A row that claims the current schema is checked against the current manifest like any row, which is what happens to every row today.

- Alternative: apply every earlier migration to each pulled row. Rejected: the core would need the migrations as steps, and steps replayed on rows of unknown age can change a row that was already in the new shape.

### A site keeps uploads in one place: git, or a named store

Without `media` in its manifest, a site keeps uploaded images in `data/files/`, as the code does today. With `"media": {"store": "photos"}`, the named store holds them, `pull` writes nothing to `data/files/`, and `check` reports any entry there. The row's value, the checks on an uploaded image and the build's `files/` folder are the same in both.

Reasons:

- The checks that make an image safe to publish do not depend on where the file is kept.
- The demo in this public repository has no bucket, and a site with a few small images needs no storage account.
- A site that names a store gets the rule issue #182 asks for, checked on every `check`.

This change adds requirements and modifies none that `add-uploads-and-restore` adds, so either change can be archived first. The `media-store` requirements state their own scope: a site whose manifest has `media`.

- Alternative: supersede `add-uploads-and-restore` and remove `data/files/`. Rejected: every site with an image field would need a bucket and a key, including the demo.
- Alternative: amend `add-uploads-and-restore` to hold both places. Rejected: its remaining tasks are a live run and one adapter's reads, and widening it would hold them back.

### An upload's value keeps the form `<sha256>.<ext>`

A row in a site with a store holds the same value as a row in a site without one, and the object in the store has that name. Issue #182's example writes `sha256:0000…abcd`. The hash in the existing form is the same content-addressed reference, and the extension lets a page build `files/<value>` without reading the file. A site can change where it keeps uploads without rewriting a row.

### A `file` field holds other binary files, and an `image` field is unchanged

A new field type, `file`, takes `types`, a list from `pdf`, `mp3`, `mp4` and `wav`, and `max_bytes`, at most 1 GiB. The core accepts a file only when its leading signature is one of the field's types and takes the extension from that signature. It stores the file as sent, under `<sha256>.<ext>`, because it cannot rebuild these types.

- A `file` field is allowed only in a site with `media`, so no such file is written to git.
- A `file` field refuses content with the signature of PNG, JPEG, GIF or WebP, and says to use an `image` field. An image can therefore reach a site only through the image checks, which this change leaves as they are.
- `site/shared/sitesync.js` offers a `file` value only as a download link, and builds no element that plays or shows it in the page.
- A stored file keeps whatever its author left in it, such as a PDF's author name. `docs/security.md` says so beside the type.

Alternative considered: let an `image` field take more types. Rejected: every image check is specific to the four types it parses, and a wider list would weaken them.

### A large file comes in from the owner's disk

A file line of a pull answer is base64 on one line of at most 16 MiB, so a host adapter can carry a file of about 8 MiB and no more. Raising that limit would make every adapter and the core hold a large file in memory. A larger file takes another route that uses no adapter:

`sitesync media import FILE...` reads each file from the owner's disk, hashes it while reading, checks its leading signature against the `file` types the manifest declares, copies it into the verified media folder under `<sha256>.<ext>`, stores it, reads it back and hashes it again while reading. It prints each value for the owner to put in a row, such as a `git` row for a recipe's video. The core never holds the whole file in memory on this route, and the store program moves it between a folder and the bucket.

`media import` refuses a file with an image signature, so the image checks stay the only way in for an image. `pull` through an adapter still refuses a `file` upload over 8 MiB.

### A store program does the storage work, chosen in the adapters file

The adapters file gains `stores`, keyed by the store name the manifest gives, with `program` and `env` as an adapter has, and the same refusals. A key `<absolute site folder>#<store>` overrides `<store>` for one site.

The core sends a store program one JSON line and reads JSON lines back, with the checks an adapter's answer gets. A store program cannot ask for an agent step, and no answer has a key that could hold an address, so a signed link cannot reach git, a plan or the terminal.

| Request | What the program does |
| --- | --- |
| `describe` | Lists the protocol versions it speaks. |
| `stat` with names | Answers one line per named object the store holds. |
| `list` with a cursor | Answers one line per object, in pages. |
| `put` with a folder and names | Stores the file `<folder>/<name>` for each name, replacing an object of that name. |
| `get` with a folder and names | Writes `<folder>/<name>` for each named object the store holds. |

Files travel through a folder the core creates and names, as a build travels through `dir` in a `publish` request. The core chooses the folder and every name. After a `get` it accepts the folder only when it holds regular files with names it asked for, and it trusts a file only when the file's hash equals its name.

- Alternative: extend the host adapters with storage requests. Rejected: a store is shared by every copy of a site, and a host adapter serves one copy.
- Alternative: the Claude adapter uploads to the store itself. Rejected: the core must check an upload before it is stored.

### A row names a file only after the store has given the same content back

For a site with a store, `pull` checks each upload as today and keeps the accepted file in the verified media folder, `<state>/media/`. Before it writes any rows file, for every file the merged rows newly name it:

1. asks the store which of the names it holds;
2. sends a `put` for the others;
3. sends a `get` for all of them, into a new folder, and hashes each file it gets back.

It writes the rows files only when every one of those files came back with the hash in its name. This covers an object that was already there: an object of the right name and size with other content fails step 3, and the pull stops with exit 2 and no rows file written. A size reported by `stat` is never taken as proof. A pull that stops after step 2 leaves at most objects no row names.

- Alternative: trust a checksum the store reports. Rejected: which checksum an S3-compatible service keeps, and whether it computed it from what it stored, differs by service. Reading the object back is the same for all of them.

### Nothing sitesync sends removes an object

The store requests have no delete. Reasons:

- An earlier commit of the data repository stays restorable, because the files its rows name are still in the store.
- The storage key needs to list, read and write, and needs no right to delete.

The export holds only the files that published rows name, so a photo whose row is gone stops being published at the next publish. `media check` lists the objects no row names. The owner removes one in the storage provider's console when they must.

### Four commands check, fetch, import and repair

- `sitesync media check` asks the store for the names the rows hold and reports each one missing. It lists objects no row names without failing.
- `sitesync media fetch` brings every named file the verified media folder lacks into it, and keeps a file only when its hash equals its name and it passes the rules for its field's type. `--fresh` reads every file again and reports each object whose content fails. A copy of the folder is a backup of the media, checked file by file.
- `sitesync media import` brings a file from the owner's disk into the store, as described above.
- `sitesync media push` sends the named files the store lacks, from the verified media folder or from `--from DIR`, after the same checks, and reads each one back as `pull` does. `--repair` also reads every named object the store holds and sends again each one whose content fails. It refills an empty bucket, fills a second store, repairs a damaged object, and moves a site's images out of `data/files/`.

A store that keeps versions gives a second way back: after a repair, or an overwrite by anything else, the earlier version of the object is still in the bucket for the owner to inspect or restore in the provider's console. `docs/media-store.md` tells the owner to turn versions on.

### A backup is a plain folder that sitesync can check

`sitesync backup --out OUT` writes a new folder that holds `sitesync-data.json` and `data/` as the data root holds them, and `media/` with every file any row names, published or private. It writes nothing unless the data root passes `check` and every file is in the verified media folder with the hash in its name. The folder holds ordinary rows files and ordinary files, so it can be copied, archived or read without sitesync, and the same inputs always give the same folder.

`sitesync backup --verify OUT` checks such a folder against the manifest: the id and schema, every row, and every named file's hash and type rules. A backup that was copied to other storage and back can be checked before anyone relies on it.

To restore from one, copy its `data/` and `sitesync-data.json` into a data checkout on a branch, and run `sitesync media push --from OUT/media`.

- Alternative: rely on `git clone` and `media fetch`. Rejected as the only route: a backup should not depend on the git remote and the bucket both being reachable on the day it is needed.

### Recovery uses the same commands, and one test restores into empty targets

| What was lost | What remains | How it comes back |
| --- | --- | --- |
| The data checkout | The data repository's remote, or another clone | `git clone`, then `sitesync check --data DIR` |
| The bucket, or objects in it | A copy of the verified media folder, or a second store | `sitesync media push --from DIR`, then `sitesync media check` |
| An object's content | The verified media folder, and the object's earlier version | `sitesync media push --repair` |
| The data repository and the bucket | A backup folder | Copy its rows into a new data checkout, then `sitesync media push --from OUT/media` |
| A host's rows | The data repository | `sitesync plan --restore COPY` and `apply`, for an adapter that restores |
| The verified media folder | The store | `sitesync media fetch` |

Row ids come from the rows files, so they are the same after each of these. An integration test runs the table with made-up data: it starts from a backup folder alone, with an empty data checkout, an empty fake store and an empty fake host, and ends with `media check`, `media fetch --fresh`, `plan --restore` and `pull` all reporting nothing to do.

### `sitesync-s3` serves any S3-compatible store, and Backblaze B2 is its first profile

`sitesync-s3` is a new workspace crate that uses the Rust standard library alone. It runs `curl`, which signs S3 requests with `--aws-sigv4`, the way `sitesync-pages` runs `git` and `gh`. It passes the key to `curl` in a configuration read from standard input, so the key is in no argument list and no file.

Its settings come from its environment: `SITESYNC_S3_ENDPOINT`, which must be an `https` address; `SITESYNC_S3_REGION`; `SITESYNC_S3_BUCKET`; `SITESYNC_S3_PREFIX`, by default the site's name and `/`; `SITESYNC_S3_ACCESS_KEY_ID`; and `SITESYNC_S3_SECRET_ACCESS_KEY`. It keeps a site's objects at `<prefix><name>` and refuses any other name.

`docs/media-store.md` holds a B2 profile: which endpoint and region to give, how to make an application key limited to one bucket with the rights to list, read and write, and how the bucket keeps versions. The program cannot check what a key may reach, because the S3 interface does not report it. Limiting the key is the owner's step, and the profile says so. Each statement in the profile is checked against B2's documentation when the guide is written.

The key reaches `sitesync-s3` only from a launcher. The store entry's `program` is a short script, outside every repository, that runs the user's secrets tool and then `sitesync-s3`, so the key is decrypted for that run and the core never reads it. The core refuses a store entry whose `env` has a name containing `KEY`, `SECRET`, `TOKEN` or `PASSWORD`, which covers both of the program's key settings. The entry's `env` carries the endpoint, region, bucket and prefix. The guide shows a launcher with made-up values.

`sitesync-s3` repeats nothing the store sent. Its error names the request, the object and the HTTP status, and nothing else.

- Alternative: a program for B2 alone that asks B2 what the key may reach. Rejected: it ties the first store program to one vendor, and the object requests are the same for every S3-compatible store.
- Alternative: a TLS and S3 crate. Rejected: the workspace's dependency tree holds only its own crates, and `curl` is present on the systems sitesync supports.
- Alternative: `rclone` or a vendor's command-line tool. Rejected: each keeps the key in its own configuration file, and each is one more program to install.

### A schedule runs `pull`; the core reads no clock

`pull --detailed-exitcode` exits 3 when it changed a rows file and 0 when it changed nothing, and in both cases only when the pull is a full copy of what the host holds. It exits 1 when a read ended incomplete or was cut short by a host's limit, or when it skipped a row for its schema, whether or not it wrote other rows. A schedule that treats its pulls as the site's backup therefore fails loudly on a partial one. A schedule runs it on a branch with a fixed name, commits, pushes without force and opens or updates one pull request. The branch name, the commit message and the rows files hold no time, so two runs over the same host rows produce the same files, and a run that finds nothing leaves nothing behind.

`docs/examples/data-sync.yml` is a GitHub Actions workflow for a data repository. It pins every action to a commit, asks only for the permissions to push a branch and open a pull request, runs one sync at a time, and takes the host and storage credentials from the repository's secrets. A test in CI reads the file and fails when an action is named by a tag or a permission is added. Two runs that overlap anyway are caught twice: `pull` stops when a rows file changed under it, and the push fails when the branch moved. A copy that needs an agent stops with exit 4 and a work order, as it does today.

- Alternative: a `sitesync sync` command that creates the branch and the commit. Rejected: the core makes no commit today, and the three `git` commands a schedule needs are short.

### Every new key is checked where it is read

The manifest parser refuses an unknown key under `data` or `media`, an id outside its form, a store name that breaks the name rule, a `schema` that is not a positive integer, `publish` in a site without `data`, and a `file` field without `media` or with a type outside the list. `sitesync-data.json` holds exactly its three keys. The adapters file's `stores` entries get the checks an adapter entry gets. `check --adapters` reports a store the manifest names and the adapters file lacks.

## Risks / Trade-offs

- [A site's own build reads the data root anyway] → sitesync runs no build and cannot stop one from opening a folder. The reference build takes the export folder as its only data input, and `docs/data-repository.md` tells an owner with their own build to run it where the data root is absent, such as a CI job that receives only the export.
- [Counts alone are slow to act on] → `--show-ids` and `--show-rows` give the detail to a person at a terminal, and the saved program text is in the state folder.
- [A failing adapter or store program writes a row or a key to its standard error] → For a site with `data` the core saves that text in the state folder and prints none of it. `sitesync-s3` writes its key nowhere, and a test feeds it a storage error that repeats the request's headers.
- [The name rule for a store entry's `env` is a rule about names] → A key under a name such as `S3_CRED` would pass. The guide gives the launcher as the only way to supply a key, and `sitesync-s3` reads its key from two names the rule refuses.
- [The site's build reads rows from a data checkout that is not at the plan's commit] → `plan` and `apply` check the data checkout's commit, branch and changes, and the build digest covers what the build wrote. The build is the site's own program.
- [A key that reaches more than one bucket] → sitesync cannot detect it. The guide's first step is a key limited to one bucket, and the store requests never remove an object.
- [A file a reader wants erased stays in the store] → `media check` names objects no row holds. The owner removes the object and its versions in the provider's console.
- [A row written under an old schema waits on its host] → `pull` names it on every run until the owner brings it in or the reader writes it again on the new page. Nothing is lost while the host holds it; on a ChatGPT Site the 10,025-row limit bounds how long that is safe.
- [A reader sends a false schema number] → The row is checked against the current manifest, as every row is today.
- [The store is unreachable during a pull] → No rows file is written and the pull exits 2. The next pull reads the same rows again.
- [Every new file is downloaded once after it is stored] → The download is the only proof of content that every S3-compatible store gives. For a large imported file it doubles the transfer.

## Migration Plan

Additive. A manifest without `data`, `schema` or `media` is read as before, an adapters file without `stores` starts no store program, and an adapter without `row_schema` serves a site at schema 1 as before.

To move an existing site's rows: create the data repository, add `sitesync-data.json` with a new id, move `data/*.jsonl` unchanged, add `data` to the manifest, mark the collections to publish, and run `check --data DIR`. To move its images: add `media` to the manifest and a `stores` entry to the adapters file, run `sitesync media push --from SITE/data/files`, then `sitesync media check`, then remove `data/files/` in a commit. Git history keeps the old files; rewriting history to drop them is the owner's choice.

To go back, remove the manifest keys and move the files back. Rows and upload values are the same in both layouts.

## Open Questions

None.
