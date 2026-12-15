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
| `author_id`, `author_name` | Optional. The host's opaque id for the author, and a display name. |
| `created_at` | Optional. The time the host recorded, in UTC, such as `2026-12-10T14:03:00Z`. |
| `source_url` | Optional. Where the row can be seen on its host. |

The other keys are the collection's declared fields.

The writer escapes `<`, `>`, `&`, U+2028 and U+2029, so a rows file can be placed inside a page's `<script>` element without closing it.

## How `pull` merges

`sitesync pull --from COPY` reads one host's rows and merges them. With a rows file it reads one collection from that file. Without one it reads, through the copy's [adapter](adapters.md), every collection kept in git whose access on that copy is `write` or `form`, and writes all the rows files together after every collection was read and checked.

The merge works the same way for both:

- The core stamps every row with the host given by `--from`, whatever the row says. A host can only add or change its own rows.
- `append`: rows git lacks are added. A row already in git is left alone, so pulling twice adds nothing.
- `state`: the host's rows in git are replaced by the rows given, but only when the read says it is complete (`--complete`, or `"complete": true` in the file, or an adapter's last page with `complete: true`). Otherwise nothing changes.
- Removal guard: a complete read that is empty, while git holds rows from that host, stops. So does a read that would remove more than one row and more than half of the host's rows. `--allow-removal` accepts the read.
- Only declared fields are kept. A row that breaks a field's type, length or pattern, or holds a control character, is skipped with the reason. Email addresses in text become `[email removed]`, and an author name that holds one is dropped. A field's length and pattern are checked after that change, on the text as it is stored, so a text near its maximum that holds an address can be skipped as too long.

A rows file is a JSON list of rows, or an object `{"rows": [...], "complete": true}`. Each row has `id` and the fields; it may have the author, time and source keys.

`pull` writes only `data/<collection>.jsonl`, through a temporary file and a rename. It refuses to run on the default branch: commit the result on a branch and merge it through a pull request, so a person or CI reviews every row before it reaches the default branch. sitesync finds the default branch from `--default-branch NAME`, or else from `refs/remotes/origin/HEAD`, and refuses when it has neither.

## Rows written in git

A row with host `git` is one a person wrote in git, such as a demo's starting content. `check` accepts it when its fields keep the rules. `pull --from git` is refused: those rows change only through commits.
