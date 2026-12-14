# Adapters

An adapter is a program that publishes a site's copy to one host and reads the rows readers wrote there. sitesync starts it once per request, writes one JSON line to its standard input, and reads its answer from its standard output. The adapter holds the host's details and credentials; sitesync holds neither, and runs `plan`, `apply` and `pull` the same way for every host.

This guide is for someone who writes an adapter or sets one up. It covers the adapters file, the requests and answers, and the agent step for hosts that only an AI agent's session can reach.

## Set up an adapter

The adapters file maps each copy to the program that serves it. sitesync reads it from `--adapters FILE`, or else `$XDG_CONFIG_HOME/sitesync/adapters.json`, or else `~/.config/sitesync/adapters.json`:

```json
{
  "v": 1,
  "adapters": {
    "pages": {
      "program": "/opt/sitesync/bin/sitesync-pages",
      "env": {"PATH": "/usr/bin:/bin", "HOME": "/home/sam"}
    },
    "claude": {
      "program": "/opt/sitesync/bin/sitesync-claude",
      "env": {},
      "tools": {"read": ["get_artifact", "db_list"], "write": ["publish_files"]}
    },
    "/home/sam/src/reading-list/site#claude": {
      "program": "/opt/sitesync/bin/sitesync-claude-test",
      "env": {}
    }
  },
  "git": {"env": {"PATH": "/usr/bin:/bin", "HOME": "/home/sam"}}
}
```

- `program` is an absolute path to a regular file. sitesync starts it with no shell and no arguments, in the folder `/`.
- `env` is the program's whole environment. Nothing from your shell reaches the adapter, so give `PATH` and any credential the adapter needs here.
- `tools` lists the tool calls the adapter may ask an agent to make; see [The agent step](#the-agent-step). An adapter that needs no agent leaves it out.
- A key `<absolute site folder>#<copy>` overrides `<copy>` for that site only.
- `git` gives the environment `git` runs with. Without it, `git` gets only your `PATH` and `HOME`, and never a `GIT_*` variable.

sitesync refuses the adapters file, and any program in it, when the path is relative, passes through a symbolic link, lies inside the site's git checkout, or can be written by a user other than its owner (group or other write permission, on the file or its folder). The repository can change what is published, but never which program runs or what it can see.

An adapter runs as you and can read your files. Treat it as code you trust, as you would any program on your `PATH`.

Run `sitesync check SITE --adapters FILE` to check that each adapter supports the access the manifest declares, such as `form` on `pages`. Without `--adapters`, `check` starts no program.

## Set up the GitHub Pages adapter

`sitesync-pages` publishes a site's build to a branch that GitHub Pages serves, and reads the rows readers send through the site's issue forms. It needs `git` and the GitHub CLI, `gh`, signed in to an account that can push to the repository.

1. Build it and copy it outside the repository, since sitesync refuses an adapter inside the checkout:

   ```sh
   cargo build --release --locked
   install -m 755 target/release/sitesync-pages ~/.local/bin/sitesync-pages
   ```

2. Sign `gh` in, and let `git` use its token: `gh auth login`, then `gh auth setup-git`.

3. Add an entry to the adapters file. Every setting comes from `env`:

   ```json
   "pages": {
     "program": "/home/sam/.local/bin/sitesync-pages",
     "env": {
       "PATH": "/usr/bin:/bin",
       "HOME": "/home/sam",
       "SITESYNC_PAGES_REPO": "sam/reading-list",
       "SITESYNC_PAGES_WORK": "/home/sam/.cache/sitesync-pages"
     }
   }
   ```

   | Name | Meaning |
   | --- | --- |
   | `SITESYNC_PAGES_REPO` | The repository, as `owner/name`. Required. |
   | `SITESYNC_PAGES_WORK` | An absolute folder for the adapter's own git repository. Required. The adapter creates it with mode 700, and refuses it when another user owns it or can write it. |
   | `SITESYNC_PAGES_BRANCH` | The branch Pages serves. Default `gh-pages`. |
   | `SITESYNC_PAGES_ROOT_SITE` | The site published at the top of the Pages site, if any. |
   | `SITESYNC_PAGES_URL` | The Pages address, ending in `/`, for a custom domain. Default `https://<owner>.github.io/<name>/`. |
   | `PATH`, `HOME` | So the adapter finds `git` and `gh`, and they find their sign-in. |

4. Plan and apply the copy. `--copy pages` plans only the Pages copy, so the other copies need no adapter yet:

   ```sh
   sitesync plan site --copy pages
   sitesync apply site site/.sitesync/plan.json
   ```

5. Once the branch exists, set the repository's Pages source to it: **Settings**, **Pages**, **Deploy from a branch**, `gh-pages`, `/ (root)`.

### Where each site goes

Several sitesync sites can share one Pages site. Site `S` is published to the folder `S/` on the branch, and its address is the Pages address followed by `S/`. The site named by `SITESYNC_PAGES_ROOT_SITE` is published at the top level instead; it replaces only the top-level files and folders its own last publish wrote. A publish never changes another site's folder.

Next to each site's files, the adapter writes `.sitesync-digest`, which holds the build's digest, and at the top it writes `.nojekyll`, so GitHub serves the files as they are. `status` computes the digest from the files on the branch, so a file someone changes on the branch by hand shows up in the next `plan`. The adapter refuses to replace a folder it did not write, and pushes without force: when someone else pushed in between, it reads the branch again, checks the plan's `from` digest again, and tries once more.

The sites share one web origin, so a script on one site can read what another stores in the browser. Publish sites you do not trust together from separate repositories.

### Rows from issue forms

`pull --from pages` reads a collection whose access on the Pages copy is `form`. The adapter finds the collection's issues by three labels, which the issue form template must apply: `sitesync row`, `site:<site>` and `collection:<collection>`. Create the labels in the repository first; GitHub leaves out a template's label that does not exist.

```yaml
labels: ["sitesync row", "site:reading-list", "collection:comments"]
```

Exactly one template in `.github/ISSUE_TEMPLATE/` on the default branch may apply those labels. The adapter reads the template to map each answer to a field: an answer's heading is the element's `label`, and the field is its `id`. It reads only the plain YAML that issue forms need, with the element types `markdown`, `input`, `textarea` and `dropdown`, and stops the pull with the line number when a template uses anything else.

Each issue, open or closed, becomes one row: the id is the issue number, the time is when the issue was opened, and the author is the GitHub account. An issue whose body the form could not have written, such as one with an extra `###` heading, gives no row; the adapter notes it and reads the others. To keep an issue out of the next pull, remove its `sitesync row` label.

## Requests and answers

Each request is one JSON object on one line. The adapter answers with one JSON object per line and exits 0. The answer ends with exactly one line that has an `ok` key, and nothing follows it. A `pull` answer puts its rows on `{"row": …}` lines before the `ok` line.

| Request | Answer |
| --- | --- |
| `{"v":1,"op":"describe"}` | `{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"agent":false,"limits":{"bytes":20971520}}` |
| `{"v":1,"op":"status","site":S,"copy":C,"record":R}` | `{"ok":true,"live":"sha256:…","address":"https://…","host_id":"…"}`, or `{"ok":true,"live":null}` when the host holds no copy |
| `{"v":1,"op":"publish","site":S,"copy":C,"record":R,"dir":"/…/.sitesync/stage/C","digest":"sha256:…","from":"sha256:…"}` | `{"ok":true,"address":"https://…","host_id":"…"}` |
| `{"v":1,"op":"pull","site":S,"copy":C,"record":R,"collection":"comments","kind":"append","cursor":null}` | `{"row":{…}}` lines, then `{"ok":true,"cursor":"…"}` for another page, or `{"ok":true,"cursor":null,"complete":true}` on the last |

- `S` and `C` are the site and copy names from the manifest, so one adapter can serve several sites. `R` is the copy's record (below), or `null` before its first publish.
- `describe` lists the protocol versions the adapter speaks, how the host takes a build (`publish`), the reader access it supports (`write` for a store the page writes to, `form` for an issue form), whether it needs an agent, and optional limits.
- `status` with `record: null` must still find a copy the adapter made earlier for this site and copy, so a publish that stopped before its record was written is found, not made twice. Name your copies so you can find them.
- `live` is the build digest the host shows: SHA-256 over one line per file, `<path>\0<hex sha256 of the file>\n`, sorted by path. Compute it the same way from what the host serves, or keep it beside the copy when you publish.
- `publish` gives a folder holding exactly the planned files. `from` is the digest `plan` saw (or `null`); a host that can update conditionally should use it, so a copy someone changed after `plan` is refused instead of overwritten.
- A pull row is `{"id":"…","at":"2026-12-14T15:04:05Z","author":{"id":"…","name":"…"},"fields":{…}}`. Only `id` is required. sitesync stamps the row with the copy's name, whatever the row says; see [Rows in git](rows.md#how-pull-merges).
- A pull's last page says `complete: true` only when it returned everything the host holds. A `state` collection whose last page says `complete: false` is left unchanged.
- An error is `{"ok":false,"error":"…"}`, with at most 4 KiB of text. A host that cannot be reached answers this way.

`address` must be an `https` URL of at most 2,048 printable ASCII characters with no user, password, query string, fragment or space. `host_id` must match `[A-Za-z0-9._:-]{1,200}`. Both are written to git, so neither may carry a signed link or a token.

sitesync refuses the whole answer, and changes nothing, when:

- a line is not a JSON object, is longer than 16 MiB, or nests deeper than 32;
- an object has a key this table does not define;
- there is no `ok` line, a second one, or any output after it;
- the adapter exits with a status other than 0, or runs past the time limit (300 seconds, or `--adapter-timeout SECS`), in which case sitesync stops it;
- a pull repeats a cursor, sends `complete` with a cursor, or goes past 1,000 pages, 100,000 rows or 256 MiB for one collection.

On failure sitesync prints the adapter's standard error, up to 64 KiB. It removes escape sequences, control characters and bidirectional formatting characters from every text an adapter supplies before printing it.

## Records, plan and apply

Each copy's record, `SITE/records/<copy>.json`, holds the keys `v`, `site`, `copy`, `address`, `host_id`, `digest` and `commit`, and nothing else. `apply` writes it after the host shows the planned digest, and leaves it for you to commit.

The build of each copy is `SITE/dist/<copy>/`, written by the site's own build. `sitesync plan` asks each adapter for `status` and writes a plan of the copies to publish; `sitesync apply PLAN` publishes them. Run `sitesync help plan` and `sitesync help apply` for what each refuses.

## The agent step

Some hosts publish only through tools in an AI agent's session. An adapter for such a host answers `describe` with `"agent":true`, and may answer any request but `describe` with the tool calls it needs:

```json
{"ok":true,"needs":[{"tool":"get_artifact","args":{"slug":"reading-list-claude"}}]}
```

sitesync checks each call against the adapter's `tools` in the adapters file. A `read` tool is allowed in every request; a `write` tool only in a `publish` during `apply`. Any other call stops the command. A round holds at most 20 calls, and one request at most 10 rounds.

When the calls pass, sitesync writes a work order to `SITE/.sitesync/work/<id>/`, prints the calls, and exits with status 4. Its last line of output is a JSON object naming the order's folder:

```text
call 1: get_artifact {"slug":"reading-list-claude"}
{"order":"/home/sam/src/reading-list/site/.sitesync/work/3f2a…"}
```

The agent then:

1. Makes each call exactly as written.
2. Saves each call's raw output: `sitesync result ORDER N FILE`, or with the output on standard input. A call that failed is saved with `--failed`. Each result is saved once, up to 16 MiB, as UTF-8 text.
3. Runs `sitesync resume ORDER`.

`resume` refuses an order that changed after sitesync wrote it. It checks the calls against the allowlist again, repeats every check `apply` makes for a publish, and sends the same request again with a `rounds` key:

```json
"rounds": [{"calls": [{"tool": "get_artifact", "args": {"slug": "reading-list-claude"}}],
            "results": [{"ok": true, "output": "…raw tool output…"}]}]
```

The adapter turns the results into its answer, or asks for another round. `resume` then continues the command where it stopped: a pull that needed the agent on its first page goes on to the next page and the next collection, and merges once at the end.

When a call has no saved result, `resume` lists the missing calls so the agent makes only those. When a write call has none, `resume` does not repeat it: it asks the adapter for `status` first, and the adapter decides from that whether the write took place.

Keep each tool's output small enough to pass through an agent's context; ask for smaller pages if it is not. A call names files by path, such as the files in the publish folder, never by content.

## Test an adapter

The repository's tests drive sitesync through `sitesync-fake-adapter`, a program that answers from a script file. Its source, `crates/sitesync/src/bin/sitesync-fake-adapter.rs`, shows the script format, and `crates/sitesync/tests/adapters.rs` shows the answers sitesync accepts and refuses. The GitHub Pages adapter's tests, in `crates/sitesync-pages/tests/`, use a local bare repository in place of GitHub and a stand-in `gh`.
