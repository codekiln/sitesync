# Design

## Context

See `proposal.md` for why. Today the SDK has `check` and a file-fed `pull` (`crates/sitesync-sdk/src/site.rs`), a strict JSON reader and writer (`json.rs`), and the manifest types (`manifest.rs`). A manifest lists copies by name (`claude`, `chatgpt`, `pages`), and each collection says what a reader can do on each copy.

Two of the three hosts publish only through tools in an AI agent's session: a Claude artifact through the artifacts connector's tools, a ChatGPT Site through the Sites plugin's tools in Codex. Neither offers a program an unattended path today. GitHub Pages can be driven entirely by `git` and `gh`.

## Goals / Non-Goals

**Goals:**

- One protocol for all three hosts, so that `plan`, `apply` and `pull` never branch on the host.
- No step of a publish or a sync written as prose for an agent to interpret: where an agent must act, it receives exact tool calls as data and returns raw results as data.
- Every security property in the design report's threat model, kept with the standard library alone.

**Non-Goals:**

- The GitHub Pages adapter itself (#37) and the AI-host adapters (#5, #6). This change ships the protocol, the core's side of it, and a fake adapter for tests.
- Writing a row into a host's store. The protocol has no such request.
- Uploaded files (#7).

## Decisions

### 1. One process per request

The core starts the adapter, writes one request line, closes the adapter's input, and reads answer lines until the adapter exits. A `pull` that pages through a host is several requests, each carrying the cursor the previous answer returned.

- Why: an adapter keeps no state between requests, so a crash or a hostile adapter cannot carry anything from one request to the next, and a test can replay any single request.
- Alternative: one long-lived process per command. Cheaper to start, but it adds framing for interleaved requests and lets adapter state leak across requests. Starting a process costs milliseconds next to a host's network round trip.

### 2. Which program runs

A user configuration file maps each copy to an adapter. The core looks for it at `$XDG_CONFIG_HOME/sitesync/adapters.json`, then `~/.config/sitesync/adapters.json`, or reads the file given with `--adapters FILE`:

```json
{
  "v": 1,
  "adapters": {
    "pages": {
      "program": "/usr/local/bin/sitesync-pages",
      "env": {"PATH": "/usr/bin:/bin:/opt/homebrew/bin", "HOME": "/home/me"}
    },
    "claude": {
      "program": "/usr/local/bin/sitesync-claude",
      "env": {},
      "tools": {"read": ["get_artifact", "db_list"], "write": ["publish_files"]}
    }
  }
}
```

- The core refuses an adapters file or program that is inside the working tree, is a symbolic link, or that a user other than the owner can write. `program` must be an absolute path to a regular file.
- The core starts the program with no shell and no arguments, in a fixed working folder outside the checkout, with an environment that holds exactly the names and values the entry gives. Values come from the user's file, never from the core's own environment, so `PATH` is pinned too.
- A key that is an absolute site folder followed by `#<copy>` overrides `<copy>` for that site only. A key by site name would let a pull request rename a site to pick another adapter.
- `tools` is the allowlist for the agent step (decision 4).
- `plan` prints each adapter's path.
- Why: the manifest is in the repository, so a pull request can change it. Keeping the program, its environment and its tools in the user's own file means a pull request can change what is published but never what runs. The core reads `HOME` and `XDG_CONFIG_HOME` only to find this file.
- Limit: an adapter runs as the user, so it can read the user's files. Isolating it further needs the operating system's sandbox, which the core does not configure. The docs say to treat an adapter as trusted code.

### 3. Requests and answers

Every line is one JSON object read with the existing strict reader. A request or answer with a key the protocol does not define is an error.

| Request | Answer |
| --- | --- |
| `{"v":1,"op":"describe"}` | `{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":false,"limits":{"bytes":20971520}}` |
| `{"v":1,"op":"status","site":S,"copy":C,"record":R}` | `{"ok":true,"live":"sha256:…","address":"…","host_id":"…"}` or `{"ok":true,"live":null}` |
| `{"v":1,"op":"publish","site":S,"copy":C,"dir":"/staging/…","digest":"sha256:…","from":"sha256:…","record":R}` | `{"ok":true,"address":"https://…","host_id":"…"}` |
| `{"v":1,"op":"pull","site":S,"copy":C,"record":R,"collection":"comments","kind":"append","cursor":null}` | zero or more `{"row":{…}}` lines, then `{"ok":true,"cursor":"…"}` or `{"ok":true,"cursor":null,"complete":true}` |

- Versions: `describe` is the only request sent without knowing the adapter. It lists the versions the adapter speaks; the core uses the highest one both know and refuses an adapter with none in common. A later version may add keys; within one version, unknown keys stay errors.
- Framing: an answer counts only when the adapter writes its lines, ends with exactly one `ok` line, writes nothing after it, and exits 0. The core reads standard output and standard error on separate threads so neither pipe can block the adapter. Standard error is kept to 64 KiB, control characters removed, and printed only on failure.
- `S` and `C` are the site and copy names, so one adapter can serve several sites. `R` is the copy's record, or `null` before the first publish. With `null`, `status` must look for a copy the adapter created earlier for this site and copy (an adapter names its copies so it can find them) and return its `address` and `host_id`, so a publish that crashed before its record was written is found, not duplicated.
- `status` that cannot reach the host answers `ok:false`. `live: null` means the host holds no copy. `plan` and `apply` treat the two differently: no copy is a publish step, an unreachable host is an error.
- `publish.from` is the live digest the plan saw. An adapter whose host can update conditionally, such as one that takes the version it replaces, uses it, so a copy changed by someone else after `plan` is refused instead of overwritten.
- `access` lists the reader access the host supports (`write` for a store the page writes to, `form` for an issue form) and `publish` says how the host takes a build. `check` asks adapters only when given `--adapters`, so a plain `check` stays offline and adapter-free in a pre-commit hook.
- `address` must be an `https` URL of at most 2,048 printable ASCII bytes with no user, password, query string, fragment or space, and `host_id` must match `[A-Za-z0-9._:-]{1,200}`. Both reach git, so neither may carry a signed link or a token.
- A pull row is `{"id":"…","at":"2026-12-14T15:04:05Z","author":{"id":"…","name":"…"},"fields":{…}}`. The core maps it to the merge's input: `id` to `host_id`, `at` to `created_at`, `author.id` to `author_id`, `author.name` to `author_name`, and `fields` to the declared fields. It stamps the origin from the copy name.
- An error answer is `{"ok":false,"error":"…"}`, at most 4 KiB. The core prints the text after removing escape sequences, C0 and C1 control characters and bidirectional overrides, as it does for every adapter-supplied text it prints, and stops.
- Limits: one line up to 16 MiB, nesting depth 32, 100,000 rows and 256 MiB per collection pull, 1,000 pages, a cursor up to 4 KiB, and a time limit per request (default 300 seconds, `--adapter-timeout`). On the time limit the core kills the adapter and abandons its reader threads without waiting for them, so a child process that still holds a pipe cannot hold up the core. The time limit reads a monotonic timer; this is the one place the core measures time, and nothing it writes depends on it.

### 4. The agent step

An adapter for a host that only an agent can reach answers `describe` with `"agent":true`, and may answer a request with the tool calls it needs:

```json
{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"…"}}]}
```

- The core checks each call against the adapter's `tools` allowlist: read tools are allowed in every request, write tools only in `publish` during `apply`. Any other tool, or a write tool in `status` or `pull`, is refused. At most 20 calls a round and 10 rounds a request.
- The core writes a work order, `<state>/work/<order id>/order.json`, where `<state>` is `<site>/.sitesync/` and `.sitesync/` is ignored by git and must not be a symbolic link. The order holds a random id, the round, the request, the calls, and the state of the command that was running: for `apply`, the plan file and the step; for `pull`, the collection, the cursor, and the pages already read, which are kept in the order's folder. `resume` continues that command where it stopped, so a pull that needs the agent on page one goes on to page two and the next collection, and still merges once at the end. The core prints each call with escape sequences removed, then, as its last line, a JSON object with the order's folder, and exits 4.
- A call refers to files by path, never by content: a publish call names the staging folder's files, which the connector reads from disk.
- The agent makes each call exactly as written and saves each tool's raw output as a file: where its harness already saves a tool's output to a file, it copies that file with `sitesync result <order folder> <n> <file>`; otherwise it writes the output it received. A call that failed is saved with `sitesync result --failed`. The agent does not reformat or escape anything. An output too large to pass through an agent's context is a reason for the adapter to ask for smaller pages.
- `sitesync resume <order folder>` checks that `order.json` still matches the hash the core keeps in `<state>/orders`. That catches an order changed by mistake; it is no defense against a program running as the user, which could change both. The defense is that `resume` trusts nothing in the order it can check again: for a publish it repeats every check `apply` makes (decision 6) and digests the staging folder again, and every call is checked against the allowlist again. It then sends the request again with the results, read from the files, each capped at 16 MiB. The adapter turns the results into its answer, or asks for another round, which is a new order.
- Each result file is written once. If the agent stops halfway, `resume` reports which results are missing, and the agent makes only those calls. A write call whose result is missing is not repeated blindly: `resume` asks the adapter for `status` first, which may itself need an agent round, and the adapter decides from that whether the write landed.
- Why: the hosts' tools exist only in an agent's session, and the protocol must not branch on the host. The agent's work is to make listed calls and save outputs, with nothing to interpret. The adapter, a program that can be tested, decides what the results mean.
- Limit: a tool's result passes through the agent's context, so a reader's row can try to instruct the agent. The allowlist bounds what such text can make the agent do through sitesync. The documentation that ships for agents says to make only the listed calls.
- Alternative: an adapter that speaks the connector's protocol directly. Neither host documents an unattended path today, and it would need a credential in the adapter's environment. Such an adapter answers `"agent":false` and the core never notices.

### 5. Records and the build digest

A copy's record is `<site>/records/<copy>.json`:

```json
{"v":1,"site":"chat","copy":"claude","address":"https://…","host_id":"…","digest":"sha256:…","commit":"<40 hex>"}
```

- The keys are fixed and their values have the patterns in decision 3. There is no time: the commit dates the publish.
- The build for a copy is `<site>/dist/<copy>/`, written by the site's own build. The digest is SHA-256 over the lines `<path>\0<sha256 of file>\n`, one per regular file, sorted by path bytes. A symbolic link, a device file, a path with a control character, or more than 10,000 files or 64 MiB in all is refused.
- The core writes a record only under a `records/` folder that is not a symbolic link, through a temporary file and a rename, as `pull` writes rows.
- SHA-256 is about 120 lines with the standard library, tested against the NIST vectors.

### 6. Plan and apply

- `sitesync plan [SITE] [--out FILE] [--detailed-exitcode]` asks each copy's adapter for `status`, compares the live digest with the build's digest and the copy's record, and writes a plan: `{"v":1,"site":…,"commit":…,"steps":[{"copy":…,"adapter":…,"op":"publish"|"record","from":…,"to":…}],"pulls":[…]}`. A `record` step writes a missing or stale record for a copy that already shows `to`, which is how a publish that crashed before its record is finished. `plan` refuses a checkout with uncommitted changes, so `dist/` comes from a committed state. `pulls` lists, for information, the collections a `pull` from each copy would read. It exits 0, or with `--detailed-exitcode` 3 when there are steps, so a scheduled job can tell the cases apart without breaking `set -e` scripts.
- `sitesync apply PLAN` refuses when HEAD is not the plan's commit, the checkout has changes other than the records this plan writes and `.sitesync/`, or HEAD is not the tip of the default branch. The default branch is `--default-branch NAME`, or else `refs/remotes/origin/HEAD`; with neither, `apply` and `pull` refuse. A detached HEAD, as in a CI checkout, passes when it equals the default branch's tip. The core runs `git` with an argument list, the environment of the adapters file's `git` entry or else only `PATH` and `HOME`, and no `GIT_*` variable.
- For each step, `apply` digests the build again and refuses a mismatch with the step's `to`, copies the checked files to a staging folder under `.sitesync/`, and hands that folder to the adapter, so the adapter publishes exactly the bytes that were planned. It asks `status` first; a copy that already shows `to` gets its record written or checked, and nothing published.
- After a publish, `apply` asks `status` again and writes the record only when the live digest equals `to`. If the record already exists with the right digest, the step is done. A rerun after a crash therefore finds the copy through `status`, writes any missing record, and publishes nothing twice.
- `apply` leaves the new records as uncommitted changes and prints their paths. The caller commits those paths, as a scheduled job already commits its other results. A record holds no reader data.

### 7. Pull through an adapter

`sitesync pull [SITE] --from COPY [--collection NAME]` with no rows file asks the adapter for each collection declared `reach: git` whose access on that copy is `write` or `form`. A copy that only links to another copy, or gives no access, holds no rows of that collection, so it is never asked. For each collection it gathers every page, following cursors, and merges once at the end. The read is complete only when the last answer has `cursor: null` and `complete: true`; a repeated cursor, a page over the limits, or `complete` on an answer that still has a cursor is an error. Every collection is read and checked before any row file changes, and all of them are written together. Every `pull`, file-fed or not, refuses to run on the default branch.

### 8. Exit codes

`0` success or nothing to do, `1` `check` found problems, `2` error, `3` `plan --detailed-exitcode` has steps, `4` an agent step is needed: the last line of output is a JSON object naming the work order's folder.

## Risks / Trade-offs

- [The AI hosts' tools change shape] → Only the adapter parses tool results; the core sees `needs` and `results` as opaque calls and text. A broken adapter fails one copy.
- [An agent edits a work order or fakes a result] → The order's hash is kept outside the folder the agent writes. A faked result can only produce rows for that copy's own host, which arrive on a branch through a pull request, or a publish of the planned bytes.
- [A deleted copy is rebuilt with the right digest but without the rows its readers wrote there] → Restoring a host's rows is `restore` in #7; until then the page shows those rows from git like any other host's.
- [Records committed by a scheduled job on the default branch] → Records hold no reader data and no credential, and `check` refuses any unknown key in one.
- [A hand-written SHA-256 has a bug] → NIST vectors, and a cross-check against `shasum -a 256` in a test that runs where that tool exists.
- [One process per request is slow for a pull of many pages] → Pages are large (an adapter chooses its page size), and the slow part is the host.

## Migration Plan

New commands only. Existing manifests stay valid; a site without `records/` or `dist/` still passes `check`. The demo site switches its deploy to `plan` and `apply` in #38.

## Implementation notes

Choices the decisions above left open, and the places where the implementation took the safer of two readings:

- The `git` environment is a top-level `"git": {"env": {…}}` key of the adapters file, not an entry under `adapters`, since `git` is not a copy.
- The core refuses an adapters file or program that a group or other user can write, and also refuses one whose folder they can write, since a writable folder lets them replace the file. It also refuses a path with `.` or `..` in it.
- An adapter starts in `/`.
- `.sitesync/` holds a `.gitignore` with `*`, which the core writes when it makes the folder, so the folder is ignored without depending on the repository's own `.gitignore`.
- `resume` sends the results as `"rounds": [{"calls": […], "results": [{"ok": true, "output": "…"}]}]`, every earlier round included, so the adapter keeps no state between rounds. A result must be UTF-8 text.
- A finished `resume` removes the order's hash, so an order cannot be resumed twice. A `resume` that fails keeps it, so it can be retried.
- A pull order keeps the pages read so far in the order's folder, and `order.json` holds each file's digest, so the hash covers them too.
- `apply` takes the site folder as an optional first argument, as `pull` does: `sitesync apply [SITE] PLAN`. `plan` writes to `SITE/.sitesync/plan.json` unless `--out` says otherwise.
- `apply` refuses a step whose copy no longer shows the plan's `from`, in addition to passing `from` to the adapter, since not every host can update conditionally.
- A copy with no entry in the adapters file stops `plan`.
- A pull's last page must say `complete` explicitly. A `state` collection whose last page says `complete: false` is left unchanged with a note, and the other collections are still written.
- A detached HEAD at the default branch's tip counts as the default branch for `pull`, as it does for `apply`.
- When the adapter exits but a process it started still holds its output open, the core waits only until the same time limit runs out.
