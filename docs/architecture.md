# Architecture

sitesync has two parts. The core is a Rust library and a command-line program that read and write files in git. Adapters are separate programs, one per host, that talk to GitHub Pages, a Claude artifact or a ChatGPT Site. The core never talks to a host, so it holds no credential and opens no network connection; everything host-specific lives in an adapter.

This page is a map for someone reading or changing the code. To use sitesync, start with the [README](../README.md). The design report linked from the README explains why the design is this way.

## The pieces

```mermaid
flowchart TB
  CLI["sitesync, the command-line program<br/>crates/sitesync"]
  SDK["sitesync-sdk, the library<br/>crates/sitesync-sdk"]
  Git["The site in git<br/>sitesync.json, data/, records/"]
  Build["The site's own build<br/>writes dist/&lt;copy&gt;/"]
  Adapters["Adapters, one program per host<br/>chosen in the user's adapters file"]
  Agent["An AI agent's session<br/>for hosts only its tools can reach"]
  Hosts["GitHub Pages, Claude artifact, ChatGPT Site"]
  CLI --> SDK
  SDK --> Git
  Build --> SDK
  SDK --> Adapters
  Adapters --> Hosts
  Adapters -. "tool calls in a work order" .-> Agent
  Agent --> Hosts
```

- **`crates/sitesync`** parses arguments, calls the library and prints. It holds no logic of its own; `src/media_cmd.rs` holds the `media` command and `src/backup_cmd.rs` the `backup` command. `src/bin/sitesync-fake-adapter.rs` is an adapter driven by a script file, and `src/bin/sitesync-fake-store.rs` a store program that keeps objects in a folder; both are used only by tests. With `SITESYNC_FAKE_HOST`, the fake adapter also keeps rows a `restore` sends and gives them back to a later `pull`, so a test can restore into an empty host. `src/bin/sitesync-fake-sync-host.rs` is a stand-in host for the offline-sync fixture: it listens on 127.0.0.1 only, keeps rows and uploaded files in memory, and keeps the host's half of the `offline-sync` spec's write, upload and cursor contract. With `--writes document` it is instead a synthetic stand-in for a host that saves each reader's rows only as one whole document, with no atomic append and no conditional write.
- **`crates/sitesync-sdk`** does everything else, with the Rust standard library alone.
- **`crates/sitesync-pages`** is the GitHub Pages adapter. It runs `git` and `gh` itself. `src/branch.rs` publishes to a Pages branch; `src/workflow.rs` serves workflow mode, where the repository's GitHub Actions workflow deploys Pages and the adapter reads what it deployed and waits for it.
- **`crates/sitesync-claude`** is the Claude artifact adapter. It talks to no host: it answers with tool calls for an agent and reads the results the agent saves.
- **`crates/sitesync-chatgpt`** is the ChatGPT Sites adapter. Like the Claude adapter, it answers with tool calls, here for a Codex session with the Sites plugin.
- **`crates/sitesync-s3`** is `sitesync-s3`, a store program for S3-compatible object storage. It runs `curl`, which signs each request, passes the key on `curl`'s standard input, and keeps every object under `<bucket>/<prefix><sha256>.<ext>`. [The media store](media-store.md) describes its requests and settings.
- **`crates/sitesync-agent-step`** holds what the two agent-step adapters share: reading a request strictly, walking its rounds and checking each round holds the calls the adapter asks for, size limits per tool, and finding the JSON object a saved result starts with.
- **`crates/sitesync-live`** is `sitesync-live`, the program behind `mise run adapters:init`, `demo:deploy`, `live:test` and `live:teardown`. Unlike the core, it runs `git`, `gh`, `cargo` and `mise`, and reads the clock for its reports, but uses no third-party crate. It calls the library directly, always with a state folder outside the checkout, and writes work orders whose `by` names it, so `sitesync resume` refuses them and `sitesync-live resume` continues them. Its live test writes rows through orders of its own, checked against a fixed tool list. `testsite/` is the small site the live test publishes. [Make your own copy](make-your-own-copy.md) is its guide.
- **`site/`** is the demo site. Each folder in it is a sitesync site, and `site/shared/sitesync.js` is the browser module a page uses to read rows, show each collection's fallback, and use a feature through its host. A page that works offline also calls its `openLocal`, which keeps the signed-in account's writes in an IndexedDB outbox and sends them from one tab at a time, and reads the host's rows after a stored cursor into the same database; its `signOut` deletes that account's database after offering to send or save the writes still waiting. A page that opens offline calls `openShell`, which registers `site/shared/sitesync-sw.js`, the app shell service worker that keeps one stamped build in Cache Storage. On the GitHub Pages copy, `openSite` also watches the build's stamp and offers the reader a newer build, after the page's `saveBeforeUpdate` functions keep its drafts; see [Static site builds](static-sites.md#tell-readers-a-newer-version-is-published).
- **`tests/js/`** tests the browser module under `node --test` with stand-ins for the browser (`mise run js:test`). **`tests/browser/`** opens a synthetic page, `smoke-site/`, in headless Chrome against `sitesync-fake-sync-host` on localhost: `smoke.mjs` writes and reads rows (`mise run browser:smoke`), and `contract.mjs` runs the offline-sync cases the host's contract decides, each against a host that keeps the rule and one told to break it (`mise run browser:contract`), `outbox.mjs` runs the cases the page's outbox decides (`mise run browser:outbox`), and `local.mjs` the cases its conflict view, account storage, uploads and app shell decide (`mise run browser:local`). `update.mjs` stamps two builds of the chat demo's Pages copy and checks the update notice, the draft it keeps and a refused save (`mise run browser:update`). `piece.mjs` builds every copy of the canal lock demo, `site/piece`, checks each build against its adapter's `describe`, serves it as its host would and plays the piece (`mise run browser:piece`). `document.mjs` runs the two-device append case from `append-case.mjs` against the fake host's whole-document stand-in, `--writes document` (`mise run browser:document`). `expected-failures.json` marks a case as failing, on a named spec requirement, until the browser module can pass it, or as a known limit of a host model, as for `document.mjs`; `xfail.mjs` holds those runs to that list. Their shared driver, `driver.mjs`, speaks the Chrome DevTools Protocol through Node's own WebSocket, so neither folder needs a JavaScript package. The browser cases run the copies of `sitesync`, `sitesync-fake-sync-host`, `sitesync-fake-adapter` and the three host adapters that `mise run build:programs` puts in `target/programs/`. A cargo command replaces the programs in `target/debug/` each time it runs, so a case that ran those could find a program missing while `cargo test` runs beside it.

## Library modules

The modules form layers. Each uses modules in its own layer or the layers below. The one exception is `record`, which borrows `protocol`'s JSON object helper and its checks for an address, a host id and a digest, because a record holds the same values an adapter's answer does.

```mermaid
flowchart TB
  subgraph Commands["Commands"]
    publish["publish: plan and apply"]
    restore_plan["restore_plan: plan --restore"]
    restore_apply["restore_apply: apply's restore steps"]
    sync["sync: pull through an adapter, check with adapters, resume"]
    media["media: the verified media folder, media check, fetch, push and import"]
    export["export: the published collections for a build"]
    backup["backup: write and verify a backup folder"]
    stamp["stamp: the version, source commit and changelog in a build"]
  end
  subgraph Hosts["Talking to adapters"]
    agent["agent: one request, and the agent step"]
    adapter["adapter: the adapters file, starting a program"]
    protocol["protocol: requests and answers"]
    store["store: a store program's requests and answers"]
    fit["fit: a build against what its host serves"]
  end
  subgraph Site["A site on disk"]
    site["site: check, file-fed pull"]
    record["record: a copy's record"]
    git["git: commit, branch, changes"]
    merge["merge: rows files and the merge"]
    restore["restore: which lost rows to put back"]
    schema["schema: schema numbers, the migration check"]
    manifest["manifest: sitesync.json"]
    data_root["data_root: the --data checkout"]
  end
  subgraph Base["Foundations"]
    json["json: strict reader and writer"]
    text["text: patterns, trimming, email mask"]
    digest["digest: SHA-256, build digest"]
    files["files: base64 and hash checks for uploads"]
  end
  Commands --> Hosts --> Site --> Base
```

| Module | What it owns |
| --- | --- |
| `json` | The only JSON reader and writer. It refuses fractions, duplicate keys, deep nesting and oversized input, and writes sorted keys with `<`, `>` and `&` escaped. |
| `text` | Field patterns, a small regular-expression subset matched in linear time; whitespace trimming; the email mask; and cleaning adapter text before it is printed. |
| `digest` | SHA-256, and the digest of a build folder. |
| `files` | Uploaded files: strict base64 decoding and checking the bytes against the SHA-256 an adapter sent. |
| `manifest` | Parsing `sitesync.json` into types where a contradiction cannot be represented, such as a link with no reason, including each feature's ability and the merged abilities a copy uses. |
| `merge` | The format of `data/<collection>.jsonl`, including tombstones for removed rows, and merging one host's rows of one collection into it, with the removal guard. |
| `schema` | The stored rows' schema number in `sitesync-data.json`, the refusal when it differs from the manifest's, and `check --migrated-from`, which compares the rows at a commit with the working files. |
| `restore` | Deciding, from git's rows and one list read, which rows of one collection to put back on a copy's host, or why to put back none. |
| `git` | The few questions the core asks `git`, run with an argument list and a cleared environment, including reading a file at a commit for the migration check and the history questions `stamp` asks. |
| `data_root` | For a site whose manifest says `data`: checking the `--data` folder and its `sitesync-data.json`, the snapshot of both checkouts that a pull compares before it writes and a work order keeps for `resume`, and the write lock a pull holds while it checks and writes. |
| `record` | A copy's record, `records/<copy>.json`: the fixed keys and their checks. |
| `site` | A site on disk: `check`, including each `ai` feature's instructions file, and `pull` from a rows file. |
| `protocol` | The messages between the core and an adapter, and the checks on every answer. |
| `fit` | Checking a copy's build against the limits, file types and path rule its adapter's `describe` reports, including every internal link of the build's HTML on a host that serves a file only at its own path. |
| `adapter` | Finding the adapters file, refusing unsafe ones, and running one request with a time limit. |
| `agent` | Sending a request and, when the adapter needs an agent, writing the work order and continuing it with `resume`. |
| `publish` | `plan` and `apply`. |
| `restore_plan` | `plan --restore COPY`: a list read of each collection readers write on the copy, and a restore step for each collection the `restore` module plans. |
| `restore_apply` | `apply`'s restore steps: checking each step against git, reading the host before and after the write, and sending only the rows the host still lacks. |
| `sync` | `pull --from COPY` through an adapter, `check --adapters`, and continuing a command after an agent step. For a site with a media store, `pull` stores every file the rows newly name and reads it back before it writes a rows file. |
| `store` | The requests to a store program, `describe`, `stat`, `list`, `put` and `get`, and the checks on every answer and on a `get` folder. No request removes an object. |
| `media` | The verified media folder, `<state>/media/`, and `media check`, `fetch`, `push` and `import`, each file checked against its name every time it is used. |
| `export` | For a site with `data`: `sitesync export`, which writes the published collections' rows without tombstones and the uploads they name to `<state>/export/`, and the check `plan` and `apply` make that the folder holds exactly that for the data checkout's commit. |
| `stamp` | `sitesync stamp`: a build's `sitesync-build.json`, `sitesync-changelog.json` and `sitesync-changelog.html`, from the last commit that changed the build's inputs, its time, `git describe` of it and the Conventional Commit titles that changed the inputs, each checked before it is written. |
| `backup` | For a site with `data`: `backup --out`, which copies the rows of one commit and every upload they name into a new folder while it holds the data checkout's write lock, and `backup --verify`, which checks such a folder with `site::check_data` and each file against its name. |

## How the commands flow

### check

`check` reads the manifest, every rows file and every record, and reports each problem. It starts no adapter unless given `--adapters`, so it runs offline in a pre-commit hook.

### pull

`pull` brings rows that readers wrote on one copy into `data/`, on a branch, never the default branch.

```mermaid
flowchart TB
  A["sitesync pull --from COPY"]
  B["Ask the adapter for every page of each collection<br/>the copy can write or collect through a form"]
  C["Check every row against the manifest<br/>and stamp the copy as its origin"]
  D["Merge each collection<br/>append adds, state replaces after a complete read"]
  E["Write every rows file together"]
  A --> B --> C --> D --> E
```

Given a rows file after `--from COPY`, `pull` reads the rows from the file instead of asking the adapter, then checks and merges them the same way. A `state` collection read from a file also needs `--complete`.

With `--detailed-exitcode`, the command turns the report into an exit status: 3 when a file changed, 0 when none did, and 1 when a collection's read was incomplete or a row was skipped for its schema. A pull order records the flag, so `resume` ends the same way. [Pull rows on a schedule](data-sync.md) runs `pull` from a schedule.

#### A reader's submission, from the page to the git diff

Take a reader who sends a chat message on the Claude copy of `site/chat`, while git already holds a message written in git and one pulled from the ChatGPT copy.

1. The page saves the message as a row in the reader's own document in the artifact's database, with an id the page chose, such as `r1`.
2. `sitesync pull --from claude` asks `sitesync-claude` for the `messages` collection. The adapter answers with work orders; an agent reads the readers' documents with the Artifact tools and saves the results, and the adapter turns them into `{"row": …}` lines. It names the row `<reader id>-r1` and takes the author from the reader, whatever the row says. [Adapters](adapters.md#set-up-the-claude-artifact-adapter) describes the reads.
3. `merge::merge` checks each row against the manifest with `merge::clean`: undeclared fields go, email addresses are masked, and a row that breaks a field's rules is skipped.
4. `merge::merge` then stamps the row `host: "claude"` and `id: "claude:<reader id>-r1"`. The message written in git (`git:…`) and the ChatGPT message (`chatgpt:…`) are never read or rewritten, even if one of them has the same id on its own host. This is the requirement "The core stamps the origin" in the [row-merge spec](../openspec/specs/row-merge/spec.md).
5. `pull` writes `data/messages.jsonl`, sorted by host and id. On the branch, `git diff` shows one added line for the new message and no other change. A pull request then puts that line in front of a reviewer before it reaches the default branch.

### plan and apply

`plan` compares what each host shows with what the build wrote. `apply` publishes exactly what the plan names, and refuses when anything changed in between.

```mermaid
flowchart TB
  P["sitesync plan"]
  S["Ask each adapter for status:<br/>the digest the host shows"]
  D["Digest each dist/&lt;copy&gt;/"]
  F["Plan file: publish or record steps"]
  A["sitesync apply PLAN"]
  R["Refuse if the commit, branch, build<br/>or the host changed since the plan"]
  U["Stage the build, publish it,<br/>ask for status again"]
  W["Write records/&lt;copy&gt;.json"]
  P --> S --> D --> F --> A --> R --> U --> W
```

A rerun after a crash is safe: `plan` sees a host that already shows the new build and only writes its missing record. [Deploy each merge to every copy](reconcile.md) runs `plan` and `apply` after each merge, outside the core.

For a site with `data`, `plan` first requires the data checkout to be clean on its default branch, records its commit as `data_commit`, and computes the export from those rows: `export::verify` refuses a `<state>/export/` that is missing or differs. `apply` repeats both checks before it publishes. The build itself reads only that folder, so no build can be planned against rows other than the commit's or hold a private collection. [A data repository](data-repository.md#the-export-and-the-build) describes the steps.

`apply` reads the copy's status before each step and refuses a copy that no longer shows the plan's `from`. An adapter whose `describe` says `checks_from: true` makes that check itself, at the start of its `publish`, so `apply` skips its own read before a publish through it; the check closest to the first write is the one that matters. A `record` step, a step `resume` restarts after a write call with no saved result, and every other adapter still get the read first. [Adapters](adapters.md#requests-and-answers) gives the promise such an adapter makes.

### Features in plan and apply

A copy whose features `use` an ability needs an adapter that serves it. `plan` checks every copy in scope before it asks any adapter for status, and `apply` checks again before each publish, so skipping `check` skips nothing.

```mermaid
flowchart TB
  M["manifest: the abilities each copy uses,<br/>with connector grants merged and bounded"]
  D["Ask each adapter to describe itself:<br/>the abilities its host serves"]
  X["Refuse a copy that uses an ability<br/>its adapter does not serve"]
  B["Refuse a build that uses features<br/>without the same sitesync.json"]
  S["Send abilities in status and publish requests<br/>to adapters that list abilities"]
  G["Print each publish's grants in the plan"]
  M --> D --> X --> B --> S --> G
```

The adapter turns `abilities` into what its host needs, such as the Claude artifact's capability declaration. [Host abilities](abilities.md) covers what a page does with a feature at run time.

### A build that fits its host

An adapter's `describe` may report the most files, bytes and bytes in one file a copy may hold, the file types its host serves, and `"paths":"exact"` when the host serves a file only at its own path. `plan` checks each copy's build against those reports before it asks any adapter for status, and refuses the plan when the build breaks one; `check --adapters` reports the same problems for every copy that has a build. On an exact-path host the check reads each `.html` file's `href` and `src` values and refuses a link that names no file in the build, such as `notes/b` where only `notes/b.html` exists, a root-relative link, or one that climbs above the build. It compares links only with the build's list of files and fetches nothing. Each problem names up to 20 files or links and counts the rest. [Static site builds](static-sites.md) shows how a site's own build fits each host.

### Restoring a copy's rows

A host can lose the rows readers wrote on it, for example when a copy is published again to a new Claude artifact with an empty database. git still holds every row a pull brought from that copy. `plan --restore COPY` plans putting those rows back, and `apply` runs the plan. Only an adapter whose `describe` says `restore: true` takes part.

```mermaid
flowchart TB
  P["sitesync plan --restore COPY"]
  L["List read of each collection readers write on COPY:<br/>the host's rows and which readers have a list"]
  D["restore: plan a collection only when git holds<br/>every row the host holds, and only readers with no list"]
  F["Plan file: one restore step per collection,<br/>printed with the record's address and every row"]
  A["sitesync apply PLAN"]
  C["Check each step's rows against git<br/>and the record's host_id against the plan"]
  B["List read: the host holds the plan's rows<br/>plus, at most, some planned rows"]
  W["restore request with the rows still missing"]
  R["List read: the host holds exactly<br/>the plan's rows plus every planned row"]
  P --> L --> D --> F --> A --> C --> B --> W --> R
```

The plan puts back only rows whose `host` is the copy and that have an author id, and never adds to a list a reader already has, because a reader who deleted their rows looks the same as a lost list. The read after the write, not the adapter's count, decides whether the step succeeded. A restore that stopped halfway runs again from the same plan: the read before the write finds the rows already written and sends only the rest. Afterwards a second `plan --restore` and a `pull` change nothing.

### Backing up and restoring

`backup --out` copies the data root's `sitesync-data.json`, its rows files and every upload a row names into a new folder outside both checkouts. It takes the data checkout's write lock, takes a snapshot of both checkouts, runs `check`, and requires each upload in the verified media folder to hash to its name. It writes into a hidden folder beside the target, compares a second snapshot and each copied file's hash with the first, and only then renames the folder into place.

`backup --verify` treats the folder as a data root: it runs the same row and file checks as `check`, through `site::check_data`, then checks every file under `media/` against its name and reports any entry no row names.

A restore uses no command of its own: the rows files are copied into a data checkout, `media push --from` refills the store, and `plan --restore` with `apply` refills a host. The test `site_is_restored_from_a_backup_into_empty_targets` runs that path against the fake store and the fake adapter's host mode. [A data repository](data-repository.md#back-up-and-restore) gives the steps.

### The agent step

Claude artifacts and ChatGPT Sites publish only through tools in an AI agent's session. An adapter for one of them answers a request with the exact tool calls it needs. The core checks each call against the tools the user allowed for that adapter, writes a work order, and exits with code 4. The agent makes the calls, saves each raw result with `sitesync result`, and runs `sitesync resume`, which repeats the checks and continues the command. The agent never interprets instructions; it makes listed calls and saves what they return. [Adapters](adapters.md) describes the work order.

A work order records, inside its hash, the program that resumes it (`by`: `sitesync`, or `sitesync-live` with its run or deploy id), its state folder and its default branch. The hash lives in the person's order-hash folder, which `agent::locate_orders` finds from `XDG_STATE_HOME` and `HOME` alone; the CLI and `sitesync-live` pass it to every order function. `sitesync order show ORDER` prints its calls, which agent's tools they need, and which results are still missing; the `sitesync-agent-step` skill tells an agent to work from that output alone.

## Where the rules are enforced

- **No third-party crates:** `mise run deps:check` in CI.
- **Nothing live in CI:** `mise run ci` fails if it depends on a `live:`, `demo:` or `adapters:` task; `sitesync-live`'s tests use stand-ins for `gh`, the hosts and the agent.
- **No unsafe code:** `unsafe_code = "forbid"` for the whole workspace in `Cargo.toml`.
- **Which program runs:** only the user's adapters file, outside the repository, in `adapter`.
- **Hostile input:** every row, manifest, record and adapter answer is checked in `json`, `manifest`, `merge`, `record` and `protocol`, with a test named for each attack in `crates/*/tests/`.
- **Requirements:** each capability's requirements and scenarios are in `openspec/specs/`.

[Security](security.md) covers the threats these rules answer.
