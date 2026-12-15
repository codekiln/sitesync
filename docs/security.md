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

## No crates

The SDK and the CLI use the Rust standard library and nothing else. A crate that a build pulls in runs with the developer's rights at build time, through build scripts and procedural macros, and with the user's rights at run time. With no crates, the code that reads and writes the git record of reader data has no such path.

The cost is that sitesync keeps its own JSON reader, pattern matcher and argument parsing. Each is small and has tests for hostile input.

CI enforces the rule: `mise run deps:check` fails when `cargo metadata` lists any package outside the workspace. Every crate forbids unsafe code, the compiler is pinned in `rust-toolchain.toml`, `Cargo.lock` is committed, and builds use `--locked`. CI workflows read the repository only and pin each action to a commit.

## No network and no credentials

The core opens no network connection, reads no credential, and never reads the clock. The one timer it reads is a monotonic time limit that stops an adapter that runs too long; nothing the core writes depends on it.

Network code and host credentials live in host adapters: separate programs that the core starts and whose answers it treats as hostile. The user chooses each adapter, and the environment it sees, in an adapters file outside the repository, so a pull request can change what is published but never which program runs. An adapter still runs as the user, so treat it as trusted code. [Adapters](adapters.md) lists what the core refuses from one.

## Personal data

A collection with `reach: git` puts its rows in the repository's history, where a later commit cannot fully remove them. Keep a collection on its host (`reach: host`) when its rows hold anything a reader may later want erased.

## Features that call a host

A feature lets a page ask its host for a model, speech, uploads or a reader's connectors. [Host abilities](abilities.md) explains how a page uses one; these are the risks.

- **Prompt injection through rows.** A row a reader wrote, such as a tip, can tell a model what to do, and a row in git reaches every reader's conversation until a commit removes it. The browser module puts rows in a model's input only as a JSON array between markers made fresh for each call, cut to a size limit, and the demo's instructions tell the model the block is advice. That lowers the effect but cannot remove it. So the demo gives the model no tools and shows its answer only as text.
- **Model cost.** On a Claude artifact, a call counts against the reader's own Claude use. On a ChatGPT Site, the owner's API organization pays for every call. The reference route serves only signed-in readers, fixes the instructions, model and output limit in the build, limits the size of a conversation, and reserves each call against per-reader and per-feature limits before it calls the model. Use a key with its own spend limit.
- **The key sitesync never holds.** The owner adds the model key as a Site secret with the Sites plugin. sitesync never sets, reads or asks for it, and a publish changes only its own two marker variables.
- **Grants widened in a pull request.** A change to `features` can grant a copy more connector tools. `plan` prints every grant of each publish, `apply` publishes only the plan, and one copy's grants are bounded to 8 servers and 32 tools per server.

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
