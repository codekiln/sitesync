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
| `schema` | Optional. The schema number of the site's rows, a positive integer; 1 when absent. Raise it when a migration changes the shape of the rows. See [Schema numbers and migrations](rows.md#schema-numbers-and-migrations). |
| `copies` | The hosts the site is published to, such as `claude`, `chatgpt` and `pages`. `git` is reserved for rows written in git. |
| `collections` | One entry per collection of rows that readers write. |
| `media` | Optional. `{"store": "<name>"}`: readers' uploads live in the media store the adapters file's `stores` entry `<name>` serves, not in `data/files/`. See [The media store](media-store.md). |
| `features` | Optional. One entry per thing the page asks its host to do, such as asking a model or reading text aloud. See [A feature](#a-feature). |
| `secrets` | Optional. One entry per secret the site needs on some copy, such as an API key, with each copy's answer. Names only, never a value. See [A secret](#a-secret). |
| `data` | Optional. `{"id": "..."}`, an id of 16 to 64 lowercase letters and digits: the site's rows live in a [data repository](data-repository.md), given with `--data`, and each collection is private unless it says `publish`. |

A collection that declares a field named `removed` has no [tombstones](rows.md#removed-rows): there `"removed": true` is the field's value.

Every name (site, copy, collection, feature, field, form) uses lowercase letters, digits, `-` and `_`, starts with a letter, and is at most 64 characters. These names become file names and arguments, so the rule is strict.

## A collection

| Key | Value |
| --- | --- |
| `kind` | `append` or `state`. See below. |
| `reach` | `git`: rows may enter git. `host`: rows stay on the host where they were written and are never read. |
| `fields` | The fields a row may hold. Anything else is dropped. |
| `on` | What a reader can do on each copy. Every copy must appear. |
| `target` | Optional. For a `state` collection, the field that names what a row is about, such as the book a rating rates. A row whose other fields are all empty is a cleared mark and is not stored. |
| `publish` | Optional, and only in a site with `data`. `true` lets `sitesync export` give the collection's rows and the uploads they name to a build; false when absent. See [Private and published collections](data-repository.md#private-and-published-collections). |

`kind` decides how `pull` merges a host's rows:

- `append`: rows are added and stay, such as comments or messages.
- `state`: the host's read is the whole set, so a pull replaces that host's rows. Use it for anything a reader can change or take back, such as a rating, a reaction or a setting.

Choose `reach` with care. A row that reaches git stays in the repository's history even after a later commit removes it.

## A field

| Key | Applies to | Value |
| --- | --- | --- |
| `type` | all | `text`, `int`, `bool`, `image` or `file`. |
| `required` | all | `true` if a row without it is skipped. |
| `max` | `text`, `int` | The most characters, or the largest value. |
| `min` | `int` | The smallest value. |
| `pattern` | `text` | The whole value must match. |
| `max_bytes` | `image` | The largest file a reader may upload, in bytes: 1 to 4 MiB (4,194,304). Without it, 2 MiB (2,097,152). |
| `types` | `file` | The kinds of file the field takes, from `pdf`, `mp3`, `mp4` and `wav`. Required. |
| `max_bytes` | `file` | The largest file, in bytes: 1 to 1 GiB (1,073,741,824). Without it, 2 MiB (2,097,152). |

A field may not be named `id`, `host`, `host_id`, `author_id`, `author_name`, `created_at` or `source_url`, because `pull` sets those keys on every row.

A `pattern` uses a small part of regular expression syntax: literal characters, `\` before punctuation, `.`, classes such as `[a-z0-9_-]` and `[^<>]`, groups `( )`, alternatives `|`, and `?`, `*`, `+`, `{n}`, `{m,}` and `{m,n}`. The pattern must match the whole value. Anything else, such as `\d`, anchors or flags, is refused. Matching takes time in proportion to the value's length, whatever the pattern.

### An image field

An `image` field holds a picture a reader uploaded. The row keeps only the file's name, and the file itself lives in the site's `data/files/` folder.

```json
"photos": {
  "kind": "append",
  "reach": "git",
  "fields": {
    "photo": {"type": "image", "required": true, "max_bytes": 1048576},
    "caption": {"type": "text", "max": 200}
  },
  "on": {
    "claude": "write",
    "chatgpt": {"link": "claude", "reason": "Photos are uploaded on the Claude copy."},
    "pages": {"none": true, "reason": "A static page cannot take an upload."}
  }
}
```

An image field takes only `type`, `required` and `max_bytes`. `sitesync check` refuses an image field:

- in a collection with `reach` `host`, because the field brings files into git; and
- in a collection that a copy reaches through `{"form": ...}`, because an issue form cannot carry the file.

[Rows in git](rows.md#image-values) describes the value a row holds and what `check` reports about it.

### A file field

A `file` field holds a PDF, MP3, MP4 or WAV file, such as a recipe's video, kept in the site's [media store](media-store.md):

```json
"video": {"type": "file", "types": ["mp4"], "max_bytes": 536870912}
```

A file field takes only `type`, `required`, `types` and `max_bytes`. `sitesync check` refuses one in a site without `media`, in a collection with `reach` `host`, and in a collection a copy reaches through `{"form": ...}`. A file over 8 MiB cannot come through an adapter; bring it in with `sitesync media import`, as [Import a large file](media-store.md#import-a-large-file) describes.

## Access on a copy

| Value | Meaning |
| --- | --- |
| `"write"` | The copy stores the row. |
| `{"form": "<name>"}` | The copy opens the GitHub issue form `.github/ISSUE_TEMPLATE/<name>.yml`. Not allowed on a `state` collection, because a form can add a row but cannot change or take one back. |
| `{"link": "<copy>", "reason": "..."}` | The copy sends the reader to another copy, which must have `"write"` for this collection. |
| `{"none": true, "reason": "..."}` | The reader cannot use the feature on this copy. |

A `link` or `none` without a reason fails the check. The reason is shown to readers, so write it for them.

## A feature

A feature is something the page asks its host to do, such as asking a model or reading text aloud. A feature stores nothing; a collection holds rows. [Host abilities](abilities.md) explains what each host offers and who pays, and how a page uses a feature.

```json
"features": {
  "coach": {
    "needs": "ai",
    "on": {
      "claude": "use",
      "chatgpt": {"link": "claude", "reason": "This Site holds no model key, so the coach runs on the Claude copy."},
      "pages": {"link": "claude", "reason": "A static page has no model to ask."}
    }
  },
  "calendar": {
    "needs": "connectors",
    "connector": {"server": "Calendar", "tools": ["list_events"]},
    "on": {
      "claude": "use",
      "chatgpt": {"none": true, "reason": "This copy cannot reach your calendar."},
      "pages": {"none": true, "reason": "A static page cannot reach your calendar."}
    }
  }
}
```

| Key | Value |
| --- | --- |
| `needs` | The ability the feature uses: one of the six below. |
| `connector` | Only for `connectors`, and required there: `{"server": "<name>", "tools": ["<tool>", ...]}`. |
| `secrets` | Optional. The names of the [secrets](#a-secret) the feature needs, each declared in `secrets`. |
| `on` | What a reader gets on each copy. Every copy must appear. |

The six abilities:

| Ability | What the page can do |
| --- | --- |
| `ai` | Ask a model, with the instructions in `ai/<feature>.md`. |
| `presence` | Show who else has the page open. Nothing is stored. |
| `speech` | Read text aloud. |
| `dictation` | Turn the reader's speech into text. |
| `upload` | Let the reader upload a file. |
| `connectors` | Call the named tools of one of the reader's own connectors. |

### A feature's entry on a copy

| Value | Meaning |
| --- | --- |
| `"use"` | The copy asks its host for the ability. The copy's adapter must list the ability; see [Adapters](adapters.md#requests-and-answers). |
| `{"link": "<copy>", "reason": "..."}` | The page sends the reader to another copy, which must have `"use"` for this feature. |
| `{"none": true, "reason": "..."}` | The reader cannot use the feature on this copy. |

`sitesync check` refuses a feature when:

- a copy is missing from `on`, or `on` names a copy the manifest does not list;
- `needs` names an unknown ability;
- a `link` or `none` has no reason;
- an entry is `{"form": ...}`, because an issue form sends a row, not a call to the host;
- a `use` entry carries options, such as `{"use": {...}}`;
- a `link` points to its own copy, or to a copy that does not `use` the feature;
- no copy uses the feature;
- a `connectors` feature has no `connector`, or a feature that needs another ability has one;
- a server name is not 1 to 64 letters, digits, spaces, `.`, `_` and `-` that starts and ends with a letter or digit;
- a tool name is not 1 to 64 letters, digits, `_` and `-`, or a tool is listed twice;
- the features one copy uses together grant more than 8 servers, or more than 32 tools of one server; or
- the feature has the same name as a collection;
- `secrets` names a secret the manifest does not declare, or names one twice; or
- a copy uses the feature while one of its secrets is `unsupported` on that copy.

### Instructions for an `ai` feature

Each `ai` feature needs its instructions in `ai/<feature>.md` inside the site folder, such as `site/coach/ai/coach.md`. The page sends this file with every call, so a reader cannot change what the model is told to be. `check` refuses the site when the file is missing, is a symbolic link or not a regular file, is larger than 16 KiB, or is not UTF-8 text.

A feature changes what the build holds, because the build ships `sitesync.json`. `sitesync plan` refuses a build that uses features and does not hold the same `sitesync.json` as the site.

## A secret

A secret is a value a copy's host keeps for the site, such as the API key a ChatGPT Site's route sends to a model. The manifest names each secret once and says, for every copy, whether that copy's host holds it. It never holds the value: you set the value on each host that uses it, and sitesync never sets, reads or sends it.

```json
{
  "site": "coach",
  "copies": ["claude", "chatgpt", "pages"],
  "collections": {},
  "features": {
    "coach": {
      "needs": "ai",
      "secrets": ["OPENAI_API_KEY"],
      "on": {
        "claude": "use",
        "chatgpt": "use",
        "pages": {"link": "claude", "reason": "A static page has no model to ask."}
      }
    }
  },
  "secrets": {
    "OPENAI_API_KEY": {
      "purpose": "Lets the coach route on the ChatGPT copy call the OpenAI API.",
      "on": {
        "claude": "not-needed",
        "chatgpt": "use",
        "pages": {"unsupported": true, "reason": "A static page runs no server code to keep a secret."}
      }
    }
  }
}
```

A secret's name is the name you give it on the host: 1 to 64 uppercase letters, digits and `_`, starting with a letter.

| Key | Value |
| --- | --- |
| `purpose` | What the secret is for, in one line of at most 500 characters. |
| `on` | Each copy's answer. Every copy must appear. |

### A secret's answer on a copy

| Value | Meaning |
| --- | --- |
| `"use"` | The copy's host holds the secret. |
| `"not-needed"` | The copy works without it, such as a Claude artifact, where a model call uses the reader's own Claude account. |
| `{"unsupported": true, "reason": "..."}` | The copy cannot hold it, such as a GitHub Pages copy, which runs no server code. |

A feature lists the secrets it needs in its own `secrets`. On a copy that uses the feature, each of those secrets must be `use` or `not-needed`. Where a secret is `unsupported`, give the feature `link` or `none` with a reason on that copy, so readers there get the fallback instead of a broken control.

`sitesync check` prints each secret's answers and refuses a secret when:

- a copy is missing from `on`, or `on` names a copy the manifest does not list;
- an answer is anything but the three above, or an `unsupported` has no reason;
- no copy uses it;
- its name breaks the rule above; or
- it holds a key that would carry a value, such as `value`, `default` or `token`, or its name, purpose or reason looks like a value: a word of 20 or more letters and digits that mixes both, or a PEM header such as `-----BEGIN`.

The last rule catches the usual paste; it cannot prove a manifest holds no value. Write purposes and reasons in words, without hashes or ids. A build that ships `sitesync.json` publishes each secret's name, purpose and reasons, so write nothing in them that readers should not see.
