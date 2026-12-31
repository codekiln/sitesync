# Security

sitesync reads rows that anyone who can open a copy may have written, and writes them into a git repository. It treats every row, every rows file and every manifest as possibly hostile.

## What the core refuses

- **Malformed or oversized JSON.** The reader refuses duplicate keys, lone surrogates, fractions, comments, nesting deeper than 32, and input over 16 MiB, before reading further.
- **Names shaped like paths.** Site, copy, collection and field names use lowercase letters, digits, `-` and `_`. Every path sitesync writes is built from names that passed that rule, so a collection named `../../etc/passwd` names no file.
- **Symbolic links** where the data folder, a rows file, a records folder or a build file belongs.
- **Writing rows on the default branch.** Every `pull` refuses to run there, so rows reach the default branch only through a pull request.
- **Rows that claim another host.** The core stamps the origin itself.
- **Undeclared fields, values outside their rules, and control characters,** including terminal escape sequences, so a row cannot change what the person running `pull` sees.
- **A read that would erase a host's rows.** See the removal guard in [Rows in git](rows.md#how-pull-merges).
- **Patterns that could run for minutes.** The field-pattern matcher's time grows with the value's length only.

Row text stays data from end to end. The writer escapes the characters that could close a `<script>` element, and the demo pages insert row text as text, never as markup.

## Uploaded images

A reader can upload a picture for an `image` field. The picture becomes a file in the site's `data/files/` folder, published with every copy, so the file must not carry script, the reader's location or a payload that exhausts a browser. sitesync keeps a file in `data/files/` only when it meets every rule below, and `sitesync check` reports, with exit 1, each file that breaks one.

- **Still images of four types.** A file is a PNG, JPEG, GIF or WebP, recognized by its first bytes. The extension comes from those bytes, whatever type the host reports. SVG, HTML and every other type are refused, as are animated images.
- **Sizes a browser can open.** Each side of the image, and of every frame inside it, is 1 to 8,192 pixels, and the image holds at most 25,000,000 pixels. A file holds at most 10,000 parts. A JPEG with a height of 0 or two frame headers is refused. A file is no larger than the smallest `max_bytes` of the fields that name it; `check` does not read a larger one.
- **Only what the image needs to display.** sitesync rebuilds each file from the parts a browser uses to draw it, and drops the rest: Exif with its GPS location, IPTC, XMP, text chunks, a second picture and any bytes after the end of the image. A JPEG keeps its orientation. `check` reports a file that rebuilding would change, such as a phone photo committed by hand with its location still in it.
- **Named by its hash.** A file is named `<sha256>.<ext>`, where the hash is of the rebuilt bytes. `check` reports a file whose bytes no longer match its name, such as one edited by hand, and any other name, including a temporary file a stopped write left behind.
- **No links and no strays.** `data`, `data/files` and every entry in `data/files` are real folders and regular files; a symbolic link is refused. `check` reports a file that no row names.

A row holds only the file's name, never a path or an address. [Rows in git](rows.md#image-values) describes the value, and [Manifest](manifest.md#an-image-field) describes the field.

## Uploads in a media store

A site with `media` keeps its uploads in a store, and a store program, not sitesync, holds the storage key. [The media store](media-store.md) describes the setup.

- **The key stays out of sitesync.** sitesync refuses a `stores` entry whose `env` holds a name containing `KEY`, `SECRET`, `TOKEN` or `PASSWORD`. The key enters only through a launcher script the entry names as its program, which reads it from your secrets tool. A key under another name would pass this rule, so give it only through the launcher.
- **Content is proved by reading it back.** sitesync trusts a stored file only after it fetched the file and found the hash in its name. A size, a checksum or any other answer from the store is not proof.
- **No removal.** No request sitesync sends removes or renames an object, so the key needs no right to delete. To erase a file a reader asked to have removed, delete the object and its earlier versions in the storage provider's console.
- **`file` fields keep what their author left in them.** sitesync accepts a PDF, MP3, MP4 or WAV file by its leading bytes and stores it as sent, because it cannot rebuild these types. A PDF can hold its author's name, and a video its location. A `file` field refuses an image, so an image reaches a site only through the image checks above.

## A backup folder

`sitesync backup --out` writes every row, private ones included, and every upload into one folder, readable only by its owner. sitesync refuses to write it inside the site's or the data repository's checkout. Keep the folder, and the SHA256SUMS list that [Back up and restore](data-repository.md#back-up-and-restore) asks you to keep beside it, where only you can read them. The folder holds no credential and no file of the state folder.

## No crates

The SDK and the CLI use the Rust standard library and nothing else. A crate that a build pulls in runs with the developer's rights at build time, through build scripts and procedural macros, and with the user's rights at run time. With no crates, the code that reads and writes the git record of reader data has no such path.

The cost is that sitesync keeps its own JSON reader, pattern matcher and argument parsing. Each is small and has tests for hostile input. A fuzzer in `crates/sitesync-sdk/tests/fuzz.rs` feeds the JSON reader and the pattern matcher mutated and generated input: every CI run checks a fixed set of cases, and `mise run fuzz` runs for ten minutes from a random seed it prints, so a failure can be run again with `SITESYNC_FUZZ_SEED`. `crates/sitesync-sdk/tests/jsontestsuite.rs` runs the 318 parsing files of [JSONTestSuite](https://github.com/nst/JSONTestSuite) against the reader: it refuses every file the suite marks invalid, accepts every file marked valid except those with a fraction, an exponent or a duplicate key, which the reader refuses on purpose, and records its outcome for each file the suite leaves to the parser.

CI enforces the rule: `mise run deps:check` fails when `cargo metadata` lists any package outside the workspace. Every crate forbids unsafe code, the compiler is pinned in `rust-toolchain.toml`, `Cargo.lock` is committed, and builds use `--locked`. CI workflows read the repository only and pin each action to a commit.

## No network and no credentials

The core opens no network connection, reads no credential, and never reads the clock. The one timer it reads is a monotonic time limit that stops an adapter that runs too long; nothing the core writes depends on it.

Network code and host credentials live in host adapters: separate programs that the core starts and whose answers it treats as hostile. The user chooses each adapter, and the environment it sees, in an adapters file outside the repository, so a pull request can change what is published but never which program runs. An adapter still runs as the user, so treat it as trusted code. [Adapters](adapters.md) lists what the core refuses from one.

A manifest may [declare the secrets a site needs](manifest.md#a-secret), by name and with each copy's answer. The declaration holds no value, and `check` refuses a manifest that seems to hold one, without printing it.

## Personal data

A collection with `reach: git` puts its rows in the repository's history, where a later commit cannot fully remove them. Keep a collection on its host (`reach: host`) when its rows hold anything a reader may later want erased.

## Features that call a host

A feature lets a page ask its host for a model, speech, uploads or a reader's connectors. [Host abilities](abilities.md) explains how a page uses one; these are the risks.

- **Prompt injection through rows.** A row a reader wrote, such as a tip, can tell a model what to do, and a row in git reaches every reader's conversation until a commit removes it. The browser module puts rows in a model's input only as a JSON array between markers made fresh for each call, cut to a size limit, and the demo's instructions tell the model the block is advice. That lowers the effect but cannot remove it. So the demo gives the model no tools and shows its answer only as text.
- **Model cost.** On a Claude artifact, a call counts against the reader's own Claude use. On a ChatGPT Site, the owner's API organization pays for every call. The reference route serves only signed-in readers, fixes the instructions, model and output limit in the build, limits the size of a conversation, and reserves each call against per-reader and per-feature limits before it calls the model. Use a key with its own spend limit.
- **The key sitesync never holds.** The owner adds the model key as a Site secret with the Sites plugin. sitesync never sets, reads or asks for it, and a publish changes only its own two marker variables.
- **Grants widened in a pull request.** A change to `features` can grant a copy more connector tools. `plan` prints every grant of each publish, `apply` publishes only the plan, and one copy's grants are bounded to 8 servers and 32 tools per server.

### A work order's hash

sitesync keeps the SHA-256 of each work order in the person's own folder, `$XDG_STATE_HOME/sitesync/orders/<id>`, or `~/.local/state/sitesync/orders/<id>` when `XDG_STATE_HOME` is not set. `order show`, `result` and `resume` accept an order only when its hash there matches, so they refuse an order that changed after sitesync wrote it, and an order a repository carries, even with a matching hash beside it. Only `HOME` and `XDG_STATE_HOME` choose the folder: no flag, order or exit line can point sitesync at another one. sitesync refuses the folder when it lies inside the site's working tree or state folder, passes through a symbolic link, or another user can write it.

The hash shows that this person's sitesync wrote the order. It cannot stop a program that can write the person's state folder from writing a matching hash. `docs/make-your-own-copy.md` starts the agent with `--add-dir ~/.local/state/sitesync`, so an agent steered by hostile text could forge an order there. Check each call's tool against the operations the adapter uses before you make it; the `sitesync-agent-step` skill refuses any other. A forged order cannot choose which adapter runs, because `resume` refuses an order whose adapters file differs from the one it loaded. Use `--state` with a folder outside the repository to keep work orders out of the checkout; see [Keep the state outside the repository](adapters.md#keep-the-state-outside-the-repository).

### An agent session's own permissions

sitesync checks the calls in a work order, but it cannot limit what else the agent session may do. [Agent permissions](agent-permissions.md) records which Codex settings deny unrelated reads, writes, shell commands, patches and delegation, and what remains unproven. Until that is settled, no schedule runs an agent.

### A secret in a work order

The ChatGPT adapter reads the Site's environment variables to find its marker. If a saved `get_environment_variables` result shows the value of a secret, the value is already in the work order folder and in the agent's session. The adapter stops, names the folder, and never repeats the value. Then:

1. Delete the work order folder.
2. Rotate the key where it was made.
3. Set the new key as a Site secret with the Sites plugin.

## Live ids stay out of the repository

A run against your own accounts produces real ids: artifact slugs, ChatGPT project and version ids, and Site hosts. This repository is public, so tests and docs use fake ids only. Four checks keep a real one out; each works without the others.

1. **Your live-id list.** `${XDG_CONFIG_HOME:-$HOME/.config}/sitesync/live-ids.txt` holds one id per line; `#` starts a comment. It lives outside every repository. Fill it with `mise run live-ids:add FILE|DIR...`, which appends the ids not yet listed: every real-shaped id (see check 3) and every id under a key the adapters read (see [Ids found by key](#ids-found-by-key)) in any JSON file, and every string under `address` or `host_id` in a `records/*.json` file, whatever its shape. GitHub Pages addresses and host ids are public and are skipped. The lefthook `live-ids` steps refuse a commit whose staged files or message hold a listed id, and print the file and line but never the id. Ids match as plain text, so a `.` or `*` in an id matches only itself. Where the list does not exist, the steps say so and let the commit continue.
2. **Redacted fixtures.** To turn a recorded tool result into a test fixture, run `mise run fixtures:redact IN OUT`. It replaces every listed id, every real-shaped id and every id that `live-ids:add` would take by key with a fake one that depends only on the original, so the same input always gives the same fixture. It writes nothing when such an id would survive.
3. **A shape check in CI.** `mise run live-ids:scan` fails when a tracked file holds a 22-character slug of mixed-case letters and digits, a UUID or slug in a `claude.ai/artifact/` address, an `appgprj_` or `appgver_` id, or a host under `chatgpt.site`. A value that holds `fake` or an `example` host label passes, such as `FakeSlug00000000000000` or `fake-site-1.example.chatgpt.site`; other fakes go in `.mise/lib/fake-ids.txt`. The shapes are defined in `.mise/lib/live-ids.sh`.
4. **An agent rule.** The agent instructions say that live runs happen outside this repository and that a tool result enters it only through `fixtures:redact`.

`sitesync-live`, behind `mise run demo:deploy` and `mise run live:test`, adds each private id to your list as soon as it reads one in a tool result, before any record or report names it, and the mise tasks run `live-ids:add` over its state folder afterward. Its reports hold reason codes only; the hosts' own messages go to a private log beside the report. See [Make your own copy](make-your-own-copy.md).

`mise run live-ids:test` plants made-up live ids and shows each check stopping them.

### Ids found by key

An adapter's own ids do not always have a real-id shape: an artifact's `slug` is a UUID and its `version` has the form `<digits>-<hex>`. `live-ids:add` and `fixtures:redact` therefore also take a value under one of these keys, at any depth and inside JSON held in a string, such as an MCP tool result's text:

| Key | Adapter | Form taken |
| --- | --- | --- |
| `slug` | Claude | a UUID or a 22-character slug |
| `version`, `base_version` | Claude | a UUID or `<digits>-<hex>` |
| `project_id`, `version_id`, `deployment_id` | ChatGPT | 8 to 200 letters, digits and `_~.-`, holding a digit |
| `host_id` | Claude and ChatGPT | the same as `project_id` |
| `id` in a Site, Site version or deployment | ChatGPT | the same as `project_id` |

A value under one of these keys without that form, such as a package's `version` of `0.1.0-alpha.1`, is left out. The Site's host is found by its shape. The forms are defined in `.mise/lib/keyed-ids.pl`.

## Reporting a problem

Open a [GitHub issue](https://github.com/codekiln/sitesync/issues) for a bug. For a problem that could hurt users if published first, open an issue that says only that you have a security report, and the maintainer will arrange a private channel.
