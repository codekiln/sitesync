# The manifest

A site's manifest is `sitesync.json` at the top of the site folder. `sitesync check` reads it and refuses the whole site when any rule on this page is broken. An unknown key anywhere is an error.

```json
{
  "site": "reading-list",
  "copies": ["claude", "chatgpt", "pages"],
  "collections": {
    "comments": {
      "kind": "append",
      "reach": "git",
      "fields": {
        "book": {"type": "text", "required": true, "pattern": "[a-z0-9-]{1,40}"},
        "text": {"type": "text", "required": true, "max": 2000}
      },
      "on": {
        "claude": "write",
        "chatgpt": "write",
        "pages": {"form": "book-comment"}
      }
    },
    "ratings": {
      "kind": "state",
      "reach": "git",
      "target": "book",
      "fields": {
        "book": {"type": "text", "required": true},
        "stars": {"type": "int", "min": 1, "max": 5}
      },
      "on": {
        "claude": "write",
        "chatgpt": "write",
        "pages": {"link": "chatgpt", "reason": "An issue form can add a row but cannot change one."}
      }
    }
  }
}
```

## Top level

| Key | Value |
| --- | --- |
| `site` | The site's name. |
| `copies` | The hosts the site is published to, such as `claude`, `chatgpt` and `pages`. `git` is reserved for rows written in git. |
| `collections` | One entry per collection of rows that readers write. |

Every name (site, copy, collection, field, form) uses lowercase letters, digits, `-` and `_`, starts with a letter, and is at most 64 characters. These names become file names and arguments, so the rule is strict.

## A collection

| Key | Value |
| --- | --- |
| `kind` | `append` or `state`. See below. |
| `reach` | `git`: rows may enter git. `host`: rows stay on the host where they were written and are never read. |
| `fields` | The fields a row may hold. Anything else is dropped. |
| `on` | What a reader can do on each copy. Every copy must appear. |
| `target` | Optional. For a `state` collection, the field that names what a row is about, such as the book a rating rates. A row whose other fields are all empty is a cleared mark and is not stored. |

`kind` decides how `pull` merges a host's rows:

- `append`: rows are added and stay, such as comments or messages.
- `state`: the host's read is the whole set, so a pull replaces that host's rows. Use it for anything a reader can change or take back, such as a rating, a reaction or a setting.

Choose `reach` with care. A row that reaches git stays in the repository's history even after a later commit removes it.

## A field

| Key | Applies to | Value |
| --- | --- | --- |
| `type` | all | `text`, `int` or `bool`. |
| `required` | all | `true` if a row without it is skipped. |
| `max` | `text`, `int` | The most characters, or the largest value. |
| `min` | `int` | The smallest value. |
| `pattern` | `text` | The whole value must match. |

A field may not be named `id`, `host`, `host_id`, `author_id`, `author_name`, `created_at` or `source_url`, because `pull` sets those keys on every row.

A `pattern` uses a small part of regular expression syntax: literal characters, `\` before punctuation, `.`, classes such as `[a-z0-9_-]` and `[^<>]`, groups `( )`, alternatives `|`, and `?`, `*`, `+`, `{n}`, `{m,}` and `{m,n}`. The pattern must match the whole value. Anything else, such as `\d`, anchors or flags, is refused. Matching takes time in proportion to the value's length, whatever the pattern.

## Access on a copy

| Value | Meaning |
| --- | --- |
| `"write"` | The copy stores the row. |
| `{"form": "<name>"}` | The copy opens the GitHub issue form `.github/ISSUE_TEMPLATE/<name>.yml`. Not allowed on a `state` collection, because a form can add a row but cannot change or take one back. |
| `{"link": "<copy>", "reason": "..."}` | The copy sends the reader to another copy, which must have `"write"` for this collection. |
| `{"none": true, "reason": "..."}` | The reader cannot use the feature on this copy. |

A `link` or `none` without a reason fails the check. The reason is shown to readers, so write it for them.
