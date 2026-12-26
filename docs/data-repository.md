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

`pull`, `plan`, `apply` and `export` also need `--state DIR`, a folder outside both checkouts. It holds records, plans, work orders and the export, which can repeat a private row.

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
