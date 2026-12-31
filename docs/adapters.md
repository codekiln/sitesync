# Adapters

An adapter is a program that publishes a site's copy to one host and reads the rows readers wrote there. sitesync starts it once per request, writes one JSON line to its standard input, and reads its answer from its standard output. The adapter holds the host's details and credentials; sitesync holds neither, and runs `plan`, `apply` and `pull` the same way for every host.

This guide is for someone who writes an adapter or sets one up. It covers the adapters file, each adapter's setup, the requests and answers, and the agent step for hosts that only an AI agent's session can reach.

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
      "tools": {"read": ["read_artifact", "list_artifact_files"], "write": ["publish_artifact"]}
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
- `tools` lists the tool calls the adapter may ask an agent to make; see [The agent step](#the-agent-step). For the Claude artifact adapter it lists operations, which [Claude operations](#claude-operations) maps to tools. A tool may be listed under `read`, `write` or `restore`, and under only one of them; a `restore` tool is one the adapter may ask for only while it puts rows back into a host's store. An adapter that needs no agent leaves it out.
- A key `<absolute site folder>#<copy>` overrides `<copy>` for that site only.
- `git` gives the environment `git` runs with. Without it, `git` gets only your `PATH` and `HOME`, and never a `GIT_*` variable.
- `stores` maps the store name a manifest's `media` gives to the store program that serves it, with `program` and `env` as an adapter has and the same refusals. Its `env` may not hold a name containing `KEY`, `SECRET`, `TOKEN` or `PASSWORD`. [The media store](media-store.md) describes store programs and the requests sitesync sends them.

sitesync refuses the adapters file, and any program in it, when the path is relative, passes through a symbolic link, lies inside the site's git checkout, or can be written by a user other than its owner (group or other write permission, on the file or its folder). The repository can change what is published, but never which program runs or what it can see.

An adapter runs as you and can read your files. Treat it as code you trust, as you would any program on your `PATH`.

Run `sitesync check SITE --adapters FILE` to check that each adapter supports the access the manifest declares, such as `form` on `pages`, and serves every ability a copy's features `use`. Without `--adapters`, `check` starts no program.

## Set up the GitHub Pages adapter

`sitesync-pages` publishes a site's build to a branch that GitHub Pages serves, and reads the rows readers send through the site's issue forms. It needs `git` and the GitHub CLI, `gh`, signed in to an account that can push to the repository.

When a GitHub Actions workflow deploys the repository's Pages site instead of a branch, use workflow mode; see [Pages deployed by a workflow](#pages-deployed-by-a-workflow).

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

An issue form for a site above schema 1 should also apply one label `schema:<N>`, with N the manifest's `schema`. The adapter sends N as the pull row's `schema` when an issue carries exactly one such label, and none otherwise, such as for an issue with both `schema:1` and `schema:2`. Create the label in the repository too.

Each issue, open or closed, becomes one row: the id is the issue number, the time is when the issue was opened, and the author is the GitHub account. An issue whose body the form could not have written, such as one with an extra `###` heading, gives no row; the adapter notes it and reads the others. To keep an issue out of the next pull, remove its `sitesync row` label.

### Features on Pages

A static page has no host to ask, so the adapter's `describe` lists `"abilities": []`. Give each feature on the Pages copy a `link` to a copy that uses it, or `none`. The adapter refuses a `status` or `publish` request that names an ability, before it reads its settings.

### Pages deployed by a workflow

In workflow mode the repository's own deploy workflow builds and deploys Pages. `sitesync-pages` uploads nothing: `status` reads which build Pages serves, and `publish` waits until Pages serves the planned build, then `apply` writes the record. Use it when the repository's Pages source is **GitHub Actions**.

1. Add two steps to the deploy workflow, after the build and before the upload. The first records the digest of each site's folder in the upload; the second saves that record as an artifact named after the run attempt, `sitesync-digests-<attempt>`, holding `sitesync-digests.json`. Give the workflow a `concurrency` group so that one deployment runs at a time:

   ```yaml
   concurrency:
     group: pages
     cancel-in-progress: false
   ```

   ```yaml
   - run: cargo install --locked --git https://github.com/codekiln/sitesync sitesync-pages
   - run: sitesync-pages digests reading-list=_site chat=_site/chat > sitesync-digests.json
   - uses: actions/upload-artifact@v4
     with:
       name: sitesync-digests-${{ github.run_attempt }}
       path: sitesync-digests.json
   - uses: actions/upload-pages-artifact@v3
     with:
       path: _site
   ```

   Each `site=folder` pair names a sitesync site and the folder its files are uploaded from. A folder inside another pair's folder, such as `_site/chat` above, is left out of the outer site's digest. In this example `reading-list` is the site at the top of the Pages site, so the adapters file sets `SITESYNC_PAGES_ROOT_SITE` to `reading-list`. The digest is computed as `plan` computes a build's, so it matches `plan` only when the workflow uploads the same files as `SITE/dist/pages/`.

2. Let only the default branch deploy: **Settings**, **Environments**, `github-pages`, **Deployment branches and tags**, **Selected branches and tags**, with one rule naming the default branch. The adapter refuses a repository whose `github-pages` environment lets any other branch or tag deploy, including the **Protected branches only** setting, and a repository with a tag named like the default branch. Let no other workflow deploy Pages.

3. Set the mode in the adapters file. `SITESYNC_PAGES_REPO`, `SITESYNC_PAGES_WORK`, `SITESYNC_PAGES_ROOT_SITE` and `SITESYNC_PAGES_URL` keep their meaning; `SITESYNC_PAGES_BRANCH` is refused.

   | Name | Meaning |
   | --- | --- |
   | `SITESYNC_PAGES_MODE` | `workflow`. Default `branch`. |
   | `SITESYNC_PAGES_WORKFLOW` | The deploy workflow's file name in `.github/workflows/`, such as `pages.yml`. Required in workflow mode. |
   | `SITESYNC_PAGES_WAIT` | How many seconds `publish` waits for the deployment, from 15 to 1800. Default 240. |

4. Merge the change to the default branch, then plan and apply as in branch mode. `apply` waits while the workflow runs. A wait over 300 seconds needs a larger `--adapter-timeout`, such as `--adapter-timeout 960` for `SITESYNC_PAGES_WAIT=900`; otherwise sitesync stops the adapter at 300 seconds and writes no record.

The host id is `<owner>:<name>:workflow:<site>`, so a record from branch mode never matches a workflow-mode copy.

#### Who approves a publish

In branch mode nothing reaches Pages until you run `apply` on a printed plan. In workflow mode a merge to the default branch deploys, so the pull request review of that merge is the approval, and `apply` confirms and records what the workflow deployed.

#### What `status` trusts

`status` looks through the 30 newest deployments of the `github-pages` environment and takes the newest whose newest status is `success`. It answers the digest that deployment's run recorded for the site only when all of these hold:

- the deployment's commit is 40 hexadecimal characters, and its status links a run as `https://github.com/<owner>/<name>/actions/runs/<digits>`, optionally followed by `/job/<digits>`;
- that run is a run of `.github/workflows/<SITESYNC_PAGES_WORKFLOW>` on the default branch, for the same commit, started by a push or by hand, and it succeeded;
- the deployment and its `success` status were created while the run's latest attempt ran;
- among the workflow's 100 newest runs on the default branch, the run is the newest successful one, and no older run was run again after it started;
- Pages reports the deployment of that commit as `succeed`.

Who created the deployment does not count: GitHub names the person whose push started the workflow, and anyone with write access can create a deployment through the API. They cannot create a run, change when a deployment or status was created, or write Pages' own status, which is what these checks rest on. The digests come from the artifact of the run's latest attempt.

Two cases still let a person with write access make `status` answer a build Pages does not serve, by hiding a real deployment: another workflow that also deploys Pages, and a re-run of a run older than the workflow's 100 newest. Let only the named workflow deploy Pages.

These honest cases leave `status` unknown until the next successful deployment: re-running an older run after a newer one, a run that succeeds while its deploy job is skipped, a run that deploys and then fails, and a run started by `schedule` or any event other than a push or a manual start.

A deployment that fails a check, or whose `sitesync-digests-<attempt>` artifact cannot be read, gives a digest no build has, so `plan` lists a publish; the adapter's note says why. When the artifact has expired, run the workflow again, or raise its `retention-days`. `status` answers no copy when the repository has no Pages site, when the environment holds no deployment, or when the served run recorded no digest for the site.

The record's digest therefore says: the newest successful run of the named workflow on the default branch made the deployment Pages serves, Pages reports it as succeeded, and that run recorded these files' digest for this site. Anyone who can push to the default branch can change the workflow and what it records; sitesync trusts them as it trusts them with the records.

#### When `publish` stops early

`publish` checks the folder against the planned digest, then looks every 15 seconds. It answers an error before the wait ends when:

- Pages serves a build that is neither the plan's `from` nor its digest, because something was deployed after the plan;
- the workflow's newest run for the default branch's tip ended without success and no new attempt is running;
- that run is served and recorded another digest for the site, because the workflow built different files from the local build.

On a `403` or `429` answer with `Retry-After`, the adapter waits that long within the same wait.

## Set up the Claude artifact adapter

`sitesync-claude` publishes a site's build to a Claude artifact and reads the rows readers save in the artifact's database. A Claude artifact can be reached only through an AI agent's session, so the adapter never talks to the host itself: every `plan`, `apply` and `pull` stops with calls for the agent to make (see [The agent step](#the-agent-step)). The agent is a Claude Code session with either of two tool sets:

- the built-in `Artifact` and `ArtifactData` tools, from Claude Code 2.1.346; or
- the claude-artifacts connector, an MCP server that Claude Code 2.1.345 and earlier provided, whose tools Claude Code shows as `mcp__claude-artifacts__<tool>`.

Each call names an operation, and the agent makes it with the tool set its session has.

1. Build it and copy it outside the repository:

   ```sh
   cargo build --release --locked
   install -m 755 target/release/sitesync-claude ~/.local/bin/sitesync-claude
   ```

2. Add an entry to the adapters file. The `tools` lists are exactly the operations the adapter asks for:

   ```json
   "claude": {
     "program": "/home/sam/.local/bin/sitesync-claude",
     "env": {"SITESYNC_CLAUDE_TITLE": "Reading list"},
     "tools": {
       "read": ["find_artifact", "read_artifact", "list_artifact_files", "read_artifact_files",
                "read_artifact_declaration", "list_rows", "list_assets", "read_asset"],
       "write": ["publish_artifact", "declare_artifact_capabilities"]
     }
   }
   ```

   An adapters file written before these operations lists tool names such as `get_artifact`; replace its two lists with the ones above, or run `mise run adapters:init` again.

   | Name | Meaning |
   | --- | --- |
   | `SITESYNC_CLAUDE_TITLE` | The artifact's title, which must equal the `<title>` of the build's `index.html`. A first publish creates the artifact with it, and sitesync finds the artifact by it before the copy has a record. Default: the site's name. |
   | `SITESYNC_CLAUDE_URL` | The artifact's address, `https://claude.ai/artifact/<id>`. Set it to publish to an artifact that existed before sitesync, or when two of your artifacts share the title. The built-in tools name an artifact by its address. |
   | `SITESYNC_CLAUDE_SLUG` | The artifact's slug, the UUID that the connector's `get_artifact` gives as `slug` and that the built-in `Artifact` `read` shows in its first line. The connector names an artifact by its slug. |
   | `SITESYNC_CLAUDE_ICON` | The tab icon a first publish sets, one lowercase word. Default `page`. |

   Give each site its own title, or its own entry keyed `<site folder>#claude`.

   Claude keeps a page's `<title>` equal to the artifact's title and rewrites `index.html` when they differ, so the published files would no longer match the build. A publish therefore stops, before any write, when the build's `<title>` differs from the artifact's title, and names both. The adapter reads the title from the first 64 KiB of `index.html` and refuses one that holds markup, a control character, a character reference other than `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;` or a numeric one, white space at either end, or more than 200 characters.

3. Run the agent from the repository's folder, so its tools can read the staged files. Carry out each command's orders in one agent session: the built-in `Artifact` tool publishes only over a version that the same session has read.

   The built-in `Artifact` tool also publishes only files inside the session's working folders or its scratchpad, and refuses any other file before it sends anything. The working folders are the folder the session started in and each folder added with `--add-dir`. With a state folder outside the repository, such as `~/.local/state/sitesync/…`, start Claude Code with `--add-dir` naming the state folder, because `apply` stages the build there.

4. Plan and apply the copy, and let the agent make each round of calls:

   ```sh
   sitesync plan site --copy claude
   sitesync apply site site/.sitesync/plan.json
   ```

   The agent's client may read each staged file before it sends it, so a large build takes a while.

The adapter's record holds the artifact's address and its slug as `host_id`, whichever tool set wrote it, so a copy can move between the two. The adapter never changes who can see the artifact; share it from claude.ai.

### Claude operations

Each call names one of these operations. Its `args` holds `connector`, the arguments for the connector's tool, and `builtin`, the arguments for the built-in tool, or only one of the two when the other set has no such tool or sitesync lacks the artifact's slug or address. `sitesync order show` prints each call's two tools as `tools`.

| Operation | Write | Connector tool | Built-in tool and action |
| --- | --- | --- | --- |
| `find_artifact` | no | `list_artifacts` | `Artifact` `list` |
| `read_artifact` | no | `get_artifact` | `Artifact` `read` with `url` |
| `list_artifact_files` | no | `list_files` | `Artifact` `list` with `scope: "files"` |
| `read_artifact_files` | no | none | `Artifact` `read` with `url` and `paths` |
| `read_artifact_declaration` | no | `read_declaration` | none |
| `list_rows` | no | `db_list` | `ArtifactData` `list` |
| `list_assets` | no | `list_assets` | none |
| `read_asset` | no | `read_asset` | none |
| `write_rows` | yes | `db_write` | none |
| `declare_artifact_capabilities` | yes | `declare_capabilities` | none |
| `publish_artifact` | yes | `publish_files` | `Artifact` `publish` |

sitesync refuses a Claude operation call, before it writes a work order, when its `args` holds a key other than `connector` and `builtin`, when its `builtin` arguments name another action than the table's or a key the operation never takes, such as `out_dir` or `force`, or when an address is not on `https://claude.ai/artifact/`. A write operation is a write even when the adapters file lists it under `read`, so it is allowed only during `apply`: in a publish when it is listed under `write`, and in a restore when it is listed under `restore`.

The first round of a request asks for operations both sets have. The adapter tells the sets apart by their results, JSON from the connector and text from the built-in tools, and asks every later round of the request in the set that answered. With the connector, `status` and `publish` take one more round than with earlier versions of the adapter.

### Restore a Claude artifact's rows

The Claude artifact adapter takes a restore only for the artifact the copy's record names. It refuses a restore or a list read whose request has no record, even when `SITESYNC_CLAUDE_SLUG` or `SITESYNC_CLAUDE_URL` is set, and every call it asks for names the record's artifact. A restore writes with `write_rows`, the connector's `db_write`, which the built-in tools lack, so carry out its work orders in a session with the claude-artifacts connector. Add the operation to the copy's entry in the adapters file:

```json
"tools": {
  "read": ["find_artifact", "read_artifact", "list_artifact_files", "read_artifact_files",
           "read_artifact_declaration", "list_rows", "list_assets", "read_asset"],
  "write": ["publish_artifact", "declare_artifact_capabilities"],
  "restore": ["write_rows"]
}
```

### Features on a Claude artifact

The adapter's `describe` lists all six abilities. Each maps to an artifact capability:

| Ability | Capability |
| --- | --- |
| `ai` | `sample` |
| `presence` | `room` |
| `speech` | `tts` |
| `dictation` | `dictation` |
| `upload` | `assets` |
| `connectors` | `mcp`, with each server and its tools |

The manifest owns these six capabilities. A publish declares exactly the ones the request's `abilities` map to and keeps every other capability the page has, such as `db`, `user` or `ui`. Removing a feature from the manifest removes its capability at the next publish, and a capability added by hand, such as `sample`, is removed too. The adapter never opens uploads to Contributors or declares open room topics.

`status` reads the artifact's declaration and compares it with the request. When they differ, it reports a digest no build has, so `plan` lists a publish. This catches a declaration changed by hand, and a publish that stopped between its two writes.

### How the adapter knows what the artifact holds

`status` computes the build digest from each file's path and full SHA-256. The connector's `list_files` gives them. The built-in files listing shows only the first 32 digits of each SHA-256, which cannot reproduce the build digest, so the adapter asks for `read_artifact_files`, an `Artifact` `read` with `paths` naming every listed file, takes each full SHA-256 from its result, and checks that each starts with the listed digits and that the sizes and versions agree. That read returns the content of small text files too, so with the built-in tools some file content passes through the agent; the adapter reads only the lines that report each file's SHA-256.

With a record and the build, `status` first asks for `list_artifact_files` alone. When the built-in listing shows the build's host form, every path with the same size and the same first 32 digits of its SHA-256, `status` answers from that listing and the page is never read. Otherwise it makes the full read above, reusing that listing: the next round asks for the page and `read_artifact_files` together, or with the connector for `read_artifact` and `read_artifact_declaration`, so a changed build costs two rounds. A publish always makes the full read, because the `Artifact` tool republishes only a version the session has read.

The built-in `Artifact` publish stores `index.html` inside a document skeleton: one line before the page and `\n</body></html>` after it. It stores every other file unchanged. So with the built-in tools the adapter also computes the digest of the build's host form, the build with `index.html` inside that skeleton, and counts an artifact that shows exactly that digest as showing the build. The tool has changed its skeleton before, and a copy keeps the skeleton it was published in, so the adapter computes a host form for every skeleton it knows and accepts any of them. To compute it, the adapter needs the build in `status`; its `describe` says `status_build: true`, and it reads each file of the build folder once and checks the folder's digest against the request's. Each skeleton is fixed text, so only the build's own page inside a known skeleton has that SHA-256, and a page that only looks wrapped counts as its own digest. The known skeletons are the list `WRAPPERS` in `crates/sitesync-claude/src/host.rs`, newest first. If the tool changes its skeleton again, `plan` lists a publish and the read after that publish refuses it, with the SHA-256 of the stored page and of the build page in the newest known skeleton; the fix is to add the new skeleton to the top of `WRAPPERS`. The connector stores pages as sent, so its comparison is the build digest alone; an artifact published with the built-in tools and then read through the connector is published once more.

Before it reports, publishes or reads rows, the adapter checks that the artifact is your own and has the configured title, so a record changed in a pull request cannot point a publish at another artifact. With the connector, `read_declaration` answers only for the owner. With the built-in tools, the `Artifact` `read` must say `owned by you`, its slug must be the record's `host_id`, and the title comes from the page's one `<title>` element, which Claude keeps equal to the artifact's title. An editor of the artifact can change that page, so with the built-in tools this check trusts the artifact's editors as well as its owner.

Every result is read as hostile input. A built-in result is read from its first line, at the places the tool puts each value: a header that must name the artifact, version and owner the adapter expects, exactly the lines the header counts, and at most one `<artifact-stored-declaration>` block. A file listed twice, a path with `..`, a file the call did not name, or any line out of its form refuses the result.

A publish reads the artifact again and stops when it no longer shows the digest `plan` saw, before it writes anything.

- With the connector, for an existing artifact, it declares the capabilities with `declare_capabilities`, then calls `publish_files` with the version the declaration returned as `base_version` and `mode: "replace"`, so a change made in between is refused by the host, and files the build no longer holds are removed. A new artifact is published first and declared after, because a declaration needs an artifact.
- With the built-in tools, it makes one `Artifact` `publish` with the artifact's `url`, the staged `index.html` as `file_path`, the other staged files under `files`, `null` for each file the artifact holds and the build does not, and the whole declaration as `capabilities`. A new artifact gets the title and icon instead of a `url`. One call sends at most 255 files and 64 MB, so a larger build goes in several calls to the same address, each asked for only after the one before it succeeded; a later call adds to the files already there. A failed call stops the publish. The adapter does not rely on the publish result's wording: it reads the artifact again and records the copy only when the version changed, the files show the build's digest or its host form's and the declaration is the one it asked for. For a new artifact it takes the address from the publish result, which must name exactly one artifact address that no earlier list showed.

Without a record, `SITESYNC_CLAUDE_URL` or `SITESYNC_CLAUDE_SLUG`, a publish only creates a new artifact: when one of your artifacts already has the title, it stops and asks for its address or slug.

A page published as one HTML document is listed by the connector without a SHA-256. sitesync counts such a file with a hash of zeros, so the next `plan` publishes the build over it.

### Where readers' rows live

A copy whose access is `write` keeps readers' rows in the artifact's database, one document per reader:

```text
readers/<reader id>
  {"comments": [{"id": "c1", "created_at": "2026-12-14T15:04:05Z", "book": "dune", "text": "Slow start."}],
   "ratings":  [{"id": "dune", "book": "dune", "stars": 4}]}
```

- The document's id is the reader's user id in the artifact, and each key is a collection holding a list of rows. A row has an `id` of letters, digits, `_` and `-` (at most 64), an optional `created_at`, an optional `author_name` the reader chose, and the collection's fields as text, numbers or true and false.

- A row may hold `_schema`, the manifest's schema number the page followed, as `site.storedRow` gives it. The adapter sends a positive integer as the pull row's `schema`, and none when the row holds none or holds anything else; `_schema` never becomes a field, and a key `schema` stays one. No other key that starts with `_` becomes a field or makes the adapter skip the row either: such a key is the page's own, and no field name can start with `_`. A restore writes the request's `schema` as `_schema` in each row it puts back.

- The page saves a row by reading the reader's document, changing that collection's list, and writing the document back. For a `state` collection, the page replaces or removes the reader's row with the same id.

- The artifact's rules must let each reader write only their own document:

  ```json
  {"db": {"rules": [{"path": "readers", "read": "view", "write": "admin"},
                    {"path": "readers/{self}", "read": "view", "write": "interact"}]},
   "user": {}}
  ```

  A publish declares these when the page declares no database, keeping the page's other capabilities. `pull` refuses an artifact whose rules let a reader write another reader's document. Everyone who can view the artifact can read every reader's document.

#### How a page saves a row

The browser module, `site/shared/sitesync.js`, has a writer for a reader's own document, `site.readerWriter(collection)`. It is off on every published copy. Only an environment that a test makes with `readerDocumentWrites: true` turns it on; no tag, manifest key or reader setting can. The chat demo asks for the writer and, getting none, keeps new messages until the page reloads.

The writer gets the viewer's id from the artifact's `user` capability and opens `readers/<that id>` through the `db` capability; it never reads or writes another path. The page gives each row an id and keeps it for retries. The writer reads the document, adds the row to the collection's list, keeps every other row and key, and writes the whole document back. An `append` row whose id is already in the list is not written again, and a `state` row replaces the row with its id. The writer stores only the manifest's fields, `_schema`, the id and `created_at`; `pull` takes the author from the document.

The writer writes nothing, and the page's call fails, when:

- the read came from the browser's saved copy rather than from the store (`unavailable`);
- the document holds something the writer cannot read safely, such as a collection that is not a list, a row without an id, or two rows with one id (`failed`); the document is left for the artifact's owner;
- the document would grow past 256 KiB, the database's limit (`too_large`); or
- the store refuses the write (`failed`, or `not_granted`). A retry with the same row id stores the row once.

The writer is off because the database's write replaces the whole document and the last write wins. If two devices of one reader each read the document and then save a row, the second save drops the first device's row. A page has no write that the database refuses when the document has changed since it was read, and no way to add one row by itself. The connector's `db_write` can be made conditional on a document's version, but only an agent can call it.

What has been checked: the writer's calls follow the artifact runtime's type definitions, and the tests run them against a stand-in built from those definitions, which cannot show how a live artifact behaves. A test also gives the document the writer stored to `pull --from claude`, through recorded results with fake ids: the row arrives in git once, from the Claude copy, and a second pull changes nothing. The two steps run one after the other, so they show nothing about two devices saving at once. No live artifact has run the writer, and nothing yet shows that the viewer's id matches the document id `pull` lists; the live check in [#52](https://github.com/codekiln/sitesync/issues/52) covers both.

#### How pull reads readers' rows

`pull --from claude` reads `readers` ten documents at a time through the connector, and up to 1,000 in one read through `ArtifactData`; a pull through `ArtifactData` stops with an error when the artifact holds 1,000 reader documents or more. Each row's id becomes `<reader id>-<row id>`, and its author is the reader, whatever the row's `author_id` or `author` says. The row's `author_name` becomes the author's name when it meets the rule in [Author names](rows.md#author-names); any other name is dropped and the row kept. A reader can type any name, so the name is never an identity. `created_at` is the time the reader's page wrote. A document that is too large to list, or a row sitesync cannot read, is skipped and makes the read incomplete, so a `state` collection keeps its rows in git until the artifact's owner fixes or removes that reader's document.

### Uploads from a Claude artifact

A page stores the id that `upload(file)` returns in the row's `image` field. For a collection with an `image` field, `pull --from claude` also reads each upload a row points to: `list_assets` gives each asset's size and SHA-256, and `read_asset` reads its bytes in parts of up to 4 MiB. Only the connector has these tools, so carry out the orders of such a pull in a session with the claude-artifacts connector; with the built-in tools, a pull whose rows point to uploads stops with an error. Add both operations to the copy's `read` list, as the adapters file above shows.

The adapter reads each asset once per page, however many rows point to it, and reads none for a row in `have` or for a value that already names a file. It joins the parts, checks them against the SHA-256 the listing gave, and sends them on one file line whose `ref` is the asset's id. sitesync then checks the type, rebuilds the image and names the file, as [Rows in git](rows.md#image-values) describes.

A bad upload costs only its own row. The adapter answers a skipped line, and the read stays complete, for a row whose asset:

- is not in the artifact, or cannot be read;
- is larger than the field's `max_bytes`, by its listing, in which case it is never read, or by the bytes read;
- keeps sending parts past its listed size, in which case reading stops there; or
- joins to another SHA-256 than the listing gives.

`pull` itself skips a row whose bytes are not an accepted image.

One request reads at most 20 uploads and 24 MiB of them, within the 10 agent rounds a request may take. A row whose upload does not fit is skipped with a reason that says to pull again; in an `append` collection the next pull reads it, because git does not hold the row yet. A `state` collection's uploads are read on every pull, so keep its `max_bytes` low when each reader holds several uploads. The adapter refuses a `list_assets` result over 4 MiB and a `read_asset` result over 6 MiB.

## Set up the ChatGPT Sites adapter

`sitesync-chatgpt` publishes a site's build to a ChatGPT Site and reads the rows readers save in the Site's D1 database. A ChatGPT Site can be reached only through the Sites plugin in a Codex session, so the adapter never talks to the host itself: every `plan`, `apply` and `pull` stops with tool calls for Codex to make (see [The agent step](#the-agent-step)). The agent that runs this adapter's work orders is a Codex session with the Sites plugin, signed in to the account that owns the Site.

1. Create the Site once with the Sites plugin, and deploy it once, so it has an address. sitesync never creates a Site: the tool that creates one returns a source credential, and sitesync keeps every tool result in its work order on disk.

2. Make the site's build for this copy a Sites project, as the Sites plugin packages it: `dist/chatgpt/` holds `.openai/hosting.json`, whose `project_id` is the Site's, and the build itself, such as `dist/server/index.js` for a Worker and `drizzle/` for D1 migrations. The adapter publishes exactly these files and refuses a build whose `hosting.json` names another Site.

3. Build the adapter and copy it outside the repository:

   ```sh
   cargo build --release --locked
   install -m 755 target/release/sitesync-chatgpt ~/.local/bin/sitesync-chatgpt
   ```

4. Add an entry to the adapters file. The `tools` lists are exactly the calls the adapter asks for:

   ```json
   "chatgpt": {
     "program": "/home/sam/.local/bin/sitesync-chatgpt",
     "env": {"SITESYNC_CHATGPT_PROJECT_ID": "appgprj_0123abcd", "SITESYNC_CHATGPT_TITLE": "Reading list"},
     "tools": {
       "read": ["list_sites", "list_site_versions", "get_environment_variables", "get_deployment_status", "read_database_table_rows"],
       "write": ["package_site", "update_environment_variables", "save_site_version", "deploy_site_version", "save_version_and_deploy_private"]
     }
   }
   ```

   | Name | Meaning |
   | --- | --- |
   | `SITESYNC_CHATGPT_PROJECT_ID` | The Site's project id, the `id` that `list_sites` gives. Required. The copy's record must name the same Site, so a record changed in a pull request cannot point sitesync at another Site. |
   | `SITESYNC_CHATGPT_TITLE` | The Site's title, checked on every request. Default: the site's name. |
   | `SITESYNC_CHATGPT_BINDING` | The D1 binding that holds the rows table. Default `DB`. |
   | `SITESYNC_CHATGPT_TABLE` | The rows table. Default `rows`. |

5. Run Codex from the repository's folder, and allow its session only the tools above and the Sites plugin's source helper while it runs sitesync. The work order names each tool as the Sites plugin does, such as `list_sites`; Codex shows it as `mcp__codex_apps__sites_list_sites`. Save each result exactly as Codex received it, including its `structuredContent`. Run `plan` and `pull` in a session that has only the read tools: a pull passes readers' text through the agent.

6. Plan and apply the copy, and let Codex make each round of calls:

   ```sh
   sitesync plan site --copy chatgpt
   sitesync apply site site/.sitesync/plan.json
   ```

The record holds the Site's address and its project id as `host_id`. sitesync supports only addresses under `chatgpt.site`, and only a Site you own. It never changes who can see the Site; share it with the Sites plugin.

### Features on a ChatGPT Site

The adapter's `describe` lists `"abilities": ["ai"]`; it refuses any other ability in a request. A ChatGPT Site has no model of its own: the Site's server code calls a model with an API key that the Site's owner keeps as a Site secret. [Host abilities](abilities.md#the-chatgpt-route) describes the route and the key.

sitesync never sets, reads or holds that key. A publish changes only the two marker variables below and keeps every other variable. If a saved `get_environment_variables` result shows the value of a secret, the adapter stops without repeating the value, and tells you to delete the work order folder, which now holds the value, and to rotate the key. See [Security](security.md#a-secret-in-a-work-order).

### How the adapter knows which build the Site serves

No Sites tool reports a hash of a Site's files, so a publish leaves a marker in two plain environment variables on the Site: `SITESYNC_DIGEST`, the build's digest, and `SITESYNC_COMMIT`, the source commit the publish pushed. `status` reports the marker only when the Site's latest saved version has that commit, and that version's deployment succeeded with the environment the marker is part of. Otherwise it reports a digest that no build has, so `plan` lists a publish. A version saved through the plugin by hand, or another change to the Site's environment variables, makes the next `plan` publish again.

The marker is sitesync's own record of what it published, not a hash of what the Site serves. Someone who can edit the Site can set it by hand, and a deployment of an older version through the plugin is not noticed.

### What a publish does

A publish reads the Site again and stops when it no longer shows the digest `plan` saw. Then Codex:

1. Runs the step `package_site`. It is not a plugin tool: Codex gets the Site's source credential with `create_source_repository_write_credential`, passes it to the Sites plugin's `site-workflow.mjs` on standard input only, opens the Site's source in the `checkout` folder the call names, replaces every file in the folder the helper reports as `checkout_path` except `.git` with the files of `dir`, runs the helper again with `commands: []` and the call's `archive` as `archivePath`, and saves the helper's final JSON as the result. The credential never enters the work order. Prefer an account whose credential has `auth_mode` `work_proxy`, which holds no token.
2. Sets the marker with `update_environment_variables`.
3. Saves and deploys the version: `save_version_and_deploy_private` for a Site only its owner can see, or `save_site_version` and `deploy_site_version` for any other audience, as the Sites plugin's own skill does.
4. Follows the deployment with `get_deployment_status` until it ends.

When the `checkout` folder is empty, version 1.1.7 of the helper opens the Site in `.sites-checkout` inside it and reports that folder as `checkout_path`. The adapter accepts either the `checkout` folder itself or `<checkout>/.sites-checkout`, and refuses any other `checkout_path`. Codex works in the reported folder only when it is one of those two, and otherwise stops and saves the call as failed.

Before step 2 the adapter checks that the folder the result names holds exactly the staged files and that its `HEAD` is the commit the helper reports. It refuses a checkout folder that is a symbolic link, and, when the result names `.sites-checkout`, a `checkout` folder that holds anything else, such as a `.sites-checkout-*` folder left by an interrupted helper run. A deployment still running when the request's rounds run out stops the publish; the next `plan` sees how it ended.

Two publishes to one Site at the same time can both pass the check against the plan: the Sites tools have no conditional save. Publish each Site from one place.

### The rows table

A copy whose access is `write` keeps readers' rows in one D1 table, by default `rows`, which the site's Worker writes:

| Column | Holds |
| --- | --- |
| `collection` | The collection's name from the manifest. |
| `id` | The row's id, unique within the collection. |
| `member_id` | The `oai-authenticated-user-id` header of the request that wrote the row. |
| `member_name` | The decoded `oai-authenticated-user-full-name` header, or empty. |
| `data` | The row's fields, as a JSON object in text. |
| `created_at`, `updated_at` | ISO 8601 times the Worker set. |
| `schema` | Optional. The manifest's schema number the page followed when it wrote the row, an integer; the Worker takes it from the `_schema` key that `site.storedRow` adds, and leaves it out of `data`. |

```sql
CREATE TABLE rows (
  collection TEXT NOT NULL, id TEXT NOT NULL,
  member_id TEXT NOT NULL, member_name TEXT NOT NULL DEFAULT '',
  data TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  PRIMARY KEY (collection, id)
);
```

- The Worker must take `member_id` only from the header Sites adds for a signed-in visitor, never from the request's body. A row's author is whatever `member_id` holds, so this rule is what keeps a reader from writing as another reader. The adapter cannot check the Worker's code.
- The Worker should change a row with `INSERT … ON CONFLICT DO UPDATE`, which keeps the row in its place, and limit the length of each field, since the Sites plugin shortens a long value and sitesync then stops the pull. A page that keeps writes offline needs the conditional write in [The offline write and read routes](#the-offline-write-and-read-routes) instead.

`pull --from chatgpt` reads the table 25 rows at a time with `read_database_table_rows` and keeps the rows of each collection. A row's id is the table's `id`, its author is `member_id` and `member_name`, and its time is `created_at`. A `member_name` that breaks the rule in [Author names](rows.md#author-names) is dropped and the row kept. A positive integer in the `schema` column becomes the pull row's `schema`; a table without the column, a null or any other value sends none. A row whose `data` is not an object of text, numbers, true, false or null is skipped and makes the read incomplete.

The pages are read one after another, and a row deleted between two pages moves later rows back one place. An `append` collection picks up a missed row at the next pull. A `state` collection is replaced from a complete read, so it is updated only when the whole table fits in one page; with more rows, the pull leaves it unchanged and says so. The Sites plugin reads at most 10,025 rows of a table.

### The offline write and read routes

A page that keeps a reader's writes while offline, with `site.openLocal()`, needs the Site's Worker to keep the host's part of the [offline-sync contract](../openspec/specs/offline-sync/spec.md): apply each write once, check a changed row against the version its writer saw, and answer reads after a cursor. This section says what such a route receives and answers.

`tests/browser/sample-worker/sync.mjs` is a sample route. The conformance fixture runs it on this machine only, with made-up accounts and a stand-in for D1 built on Node's own SQLite. Passing the fixture shows the route keeps the contract. It does not show how a live ChatGPT Site runs the route: that has not been tried.

**The writer comes from the host.** The route takes the writer only from the `oai-authenticated-user-id` header, which a ChatGPT Site adds for a signed-in visitor, and refuses a write without it. It never takes a writer from the request body, a query or any other value the reader controls, and it refuses a body that names one. In the fixture this header is synthetic: the local runner, `tests/browser/sample-worker/serve.mjs`, drops any `oai-` header the browser sent and sets it from the test page's made-up account. In production the identity must come from the host's own sign-in.

**Each row belongs to its writer.** The route stores the writer as the row's `member_id`. A repeated mutation id is looked up only among that writer's own writes, so another reader who sends the same id finds none of them and writes nothing. A `state` write changes only a row its writer wrote. The route writes nothing to a log, so no reader's text or id leaves the request.

**Who reads which rows.** The route answers reads only for a signed-in reader. A collection's rows are shared, so every signed-in reader reads them, unless the manifest keeps them private: in a site with `data`, a collection without `publish: true` is private, as it is in git ([Private and published collections](data-repository.md#private-and-published-collections)), and a reader reads only their own rows of it. `routeCollections(manifest, copy)` in `sync.mjs` gives the route each collection the copy writes, its kind and whether it is shared. A collection given to the route by its kind alone is private.

**The table.** The route adds four columns to the [rows table](#the-rows-table): `mutation`, the id of the write that last set the row; `version`, which starts at 1 and grows by one with each change; `seq`, the row's place in the store's sequence; and `schema`. The Worker sets all four, never the page. It also keeps two tables of its own: `sitesync_mutations`, each applied mutation id under the writer who sent it, with the row as that write left it, and `sitesync_store`, the store's identity, chosen once when the database is first used. `sitesync-chatgpt` pulls a table with these columns the same as one without them. The sample creates its tables when first called; a Site whose `rows` table already exists adds the columns with a migration.

**`POST /api/write`** takes one write as a JSON object:

| Key | Holds |
| --- | --- |
| `collection` | A collection the site's manifest lets readers write. |
| `kind` | `append` or `state`, and it must match the collection's kind. |
| `mutation` | The id the page chose when the reader wrote, sent the same on every attempt: letters, digits, `_` and `-`, at most 64 characters. |
| `id` | For a `state` row, its key, such as a channel. An `append` row's id is its mutation id, so `id` is left out or equal to it. |
| `base` | For a `state` row, the `version` the reader last saw, or null for a new row. An `append` write carries none. |
| `at` | The page's time for the write. The route does not store it: `created_at` and `updated_at` are the Worker's own times, as the rows table says. |
| `fields` | The row's fields: text, numbers, true, false or null. A `_schema` key goes to the `schema` column. |

The route answers:

- `200` with `{"ok": true, "applied": true, "row": …}` when it stored the write.
- `200` with `{"ok": true, "applied": false, "row": …}` when it had already applied that mutation id. The stored row is left as the first delivery left it, and the answer carries that row, so the page can remove the write from its outbox.
- `409` with `{"ok": false, "conflict": true, "row": …}` when a `state` row no longer has the version `base` names, a new `state` row's id is taken, or the row with that id is another reader's. `row` is the current row when the reader may read it, otherwise null.
- `401` without a signed-in writer; `503` when the Worker has no database binding; in both cases the route writes nothing; `403` for a request from another origin or a body that is not `application/json`; `413` for a body over 64 KiB; `400` for any other malformed write, such as an unknown key or a text value over 4,000 characters.

Each write is one statement in a D1 batch with the record of its mutation id, so a write and its record are stored together or not at all. An `append` row is added with `ON CONFLICT DO NOTHING` on its id, and a `state` row is changed with `UPDATE … WHERE version = ?`, never with `ON CONFLICT DO UPDATE`, which would overwrite a version its writer never saw.

**`GET /api/changes?collection=C&after=CURSOR&limit=N`** answers `{"ok": true, "rows": [...], "cursor": …, "more": true|false}`: the rows of C whose `seq` is after the cursor, in `seq` order, at most N of them (1 to 1,000, default 100). With no `after` it reads from the start. A cursor is `<store>:<seq>`, from the host's own sequence and never from the reader's clock. A cursor from another store, or past this store's last row, gets `409` with `{"ok": false, "stale_cursor": true, "store": …}`, and the page reads the collection again from the start.

Each row in an answer has `collection`, `id`, `mutation`, `author` (`id`, and `name` when the row has one), `at` (the row's `created_at`), `fields`, `version` and `seq`. A read without a signed-in reader gets `401`. In a private collection, the answer holds only the reader's own rows.

**`GET /api/account`** answers `{"ok": true, "account": …}`, an id the page names its outbox after: the SHA-256, in hex, of the store's identity and the reader's host id. It is the same for one reader on one store, and it is never the host's id. The answer carries `Cache-Control: no-store`, and a request without a signed-in reader gets `401`.

**What the fixture checks.** `mise run browser:contract` runs the five host-contract cases, "Duplicate delivery", "Catching up after a flight", "The store was replaced", "Two devices change one setting" and "Two devices append to one reader document", against `sitesync-fake-sync-host` and against the sample route. For each case it also runs a copy of `sync.mjs` with the rule that case checks broken in the route's own code, such as storing a repeated mutation id as a second row, and the case must fail on that rule. `mise run browser:document` runs the two-device append case against `sitesync-fake-sync-host --writes document`, a synthetic host that saves a reader's rows only as a whole document, where the case is expected to fail; [Offline on a Claude artifact](offline.md#offline-on-a-claude-artifact) says what that shows. `mise run js:test` runs `tests/js/sample-worker-sync.test.mjs`, one test for each request the route refuses. The sample takes no uploads: whether a ChatGPT Site can take one from a page is not known.

### How a page saves a row on a ChatGPT Site

The browser module has a writer for a ChatGPT Site, `site.hostWriter(collection)`. It is off on every published copy. Only an environment that a test makes with `hostRowWrites: true` turns it on; no tag, manifest key or reader setting can. The chat demo asks for it after the Claude writer and, getting none, keeps new messages until the page reloads. The chat demo's ChatGPT build is a static Sites project with no Worker, so no published copy serves the write route.

The writer asks the Site's `GET /api/account` for the reader's account and opens the reader's outbox under it with `site.openLocal()`. Each save adds one write to the outbox and sends it to `POST /api/write`. An `append` row's id is the mutation id the outbox chose, so in git it becomes `chatgpt:<mutation id>`. A `409` or another refusal stays in the outbox for the reader to settle. A network failure, `401` or a `5xx` keeps the write, and the outbox sends it again with the same mutation id. The page gets no writer when the Site answers no account, such as for a reader who is not signed in or a Worker with no database binding.

What has been checked, on this machine only: the tests run the writer against the sample route on the D1 stand-in with made-up readers. One mutation id sent twice stores one row; two writes store two; a retry after a lost answer stores one; another reader's mutation id finds and writes nothing; a request with no identity or no database binding is refused and writes nothing. A test gives the rows the pages stored to `pull --from chatgpt` as a recorded result with fake ids (`crates/sitesync-chatgpt/tests/fixtures/page-writer-rows.json`): each row arrives in git once, from the ChatGPT copy, with its writer as author, and a second pull changes nothing.

What has not been checked: no live Site has run the route or the writer. Two facts must be seen on a live Site before the writer is turned on, as part of [#51](https://github.com/codekiln/sitesync/issues/51) (ChatGPT Sites: verify a private reader submission from publish to git):

- a signed-in reader's write reaches the Worker with `oai-authenticated-user-id`, and an `oai-` header the browser sent is dropped; and
- the Worker's D1 binding stores a write and its mutation record together in one `batch`, and a retry of that write stores nothing.

Record both with fake ids through `mise run fixtures:redact`.

## Requests and answers

Each request is one JSON object on one line. The adapter answers with one JSON object per line and exits 0. The answer ends with exactly one line that has an `ok` key, and nothing follows it. A `pull` answer puts its rows on `{"row": …}` lines, and for a collection with an `image` field its `{"file": …}` and `{"skipped": …}` lines, before the `ok` line.

| Request | Answer |
| --- | --- |
| `{"v":1,"op":"describe"}` | `{"ok":true,"versions":[1],"publish":"files","access":["write","form"],"abilities":["ai"],"agent":false,"limits":{"bytes":20971520}}` |
| `{"v":1,"op":"status","site":S,"copy":C,"record":R,"abilities":A,"dir":"/…/dist/C","digest":"sha256:…"}` | `{"ok":true,"live":"sha256:…","address":"https://…","host_id":"…"}`, or `{"ok":true,"live":null}` when the host holds no copy |
| `{"v":1,"op":"publish","site":S,"copy":C,"record":R,"dir":"/…/.sitesync/stage/C","digest":"sha256:…","from":"sha256:…","abilities":A}` | `{"ok":true,"address":"https://…","host_id":"…"}` |
| `{"v":1,"op":"pull","site":S,"copy":C,"record":R,"collection":"comments","kind":"append","cursor":null}` | `{"row":{…}}` lines, then `{"ok":true,"cursor":"…"}` for another page, or `{"ok":true,"cursor":null,"complete":true}` on the last |
| `{"v":1,"op":"pull","site":S,"copy":C,"record":R,"collection":"photos","kind":"append","cursor":null,"images":{"photo":2097152},"have":["r1"]}` | `{"row":{…}}`, `{"file":{…}}` and `{"skipped":{…}}` lines, then the same `ok` line as any pull |
| `{"v":1,"op":"pull","site":S,"copy":C,"record":R,"collection":"comments","kind":"append","cursor":null,"lists":true}` | `{"row":{…}}` and `{"list":{"author":"…"}}` lines, then the same `ok` line as any pull, with `"lists":true` on the last page |
| `{"v":1,"op":"restore","site":S,"copy":C,"record":R,"collection":"comments","key":"sha256:…","rows":[…]}` | `{"ok":true,"restored":N}` |

- `S` and `C` are the site and copy names from the manifest, so one adapter can serve several sites. `R` is the copy's record (below), or `null` before its first publish.
- `describe` lists the protocol versions the adapter speaks, how the host takes a build (`publish`), the reader access it supports (`write` for a store the page writes to, `form` for an issue form), the abilities its host can serve (optional, from `ai`, `presence`, `speech`, `dictation`, `upload` and `connectors`), whether it needs an agent, and optional limits. An unknown or repeated ability is refused. An adapter without `abilities` serves none, so a copy whose features `use` one is refused in `check --adapters`, `plan` and `apply`, and is never published.
- `dir` and `digest` in `status` are sent only to an adapter whose `describe` says `status_build: true` (optional, `false` when missing). `dir` is the absolute path of a folder that holds the build the answer is compared with, and `digest` is that build's digest: the copy's build folder in `plan`, and the staged folder and the step's digest in `apply`. An adapter asks for them when its host stores a build in a form whose digest differs from the build's, as the Claude artifact adapter does; it answers the build's digest when the host shows that form. A core older than `status_build` refuses a `describe` answer that holds it, so install the core and the adapters from the same release.
- `A`, `abilities`, is sent only to an adapter whose `describe` holds `abilities`. It holds the abilities the copy's features `use`, merged, as `{"ai":{},"connectors":{"servers":[{"server":"Calendar","tools":["list_events"]}]}}`, with servers and tools sorted, and `{}` when the copy uses none. The adapter gives the copy exactly these abilities on its host and refuses one it does not serve.
- `status` with `record: null` must still find a copy the adapter made earlier for this site and copy, so a publish that stopped before its record was written is found, not made twice. Name your copies so you can find them.
- `live` is the build digest the host shows: SHA-256 over one line per file, `<path>\0<hex sha256 of the file>\n`, sorted by path. Compute it the same way from what the host serves, or keep it beside the copy when you publish.
- `publish` gives a folder holding exactly the planned files. `from` is the digest `plan` saw (or `null`); a host that can update conditionally should use it, so a copy someone changed after `plan` is refused instead of overwritten.
- `limits` in `describe` (optional) may hold `bytes`, the most bytes in one copy; `files`, the most files in one copy; `file_bytes`, the most bytes in one file; and `types`, the file types the host serves. Each number is a positive integer. `types` lists at most 200 distinct extensions, each 1 to 16 lowercase ASCII letters or digits with no dot, or `""` for a file with no extension. `paths` (optional, `"pretty"` when missing) is `"exact"` when the host serves a file only at its own path, or `"pretty"` when it also serves `x.html` and `x/index.html` for `x`. sitesync refuses any other key or value in `limits` and any other `paths`. `plan` and `check --adapters` check each copy's build against what its adapter reports, and on an `"exact"` host check every link in the build's HTML; [Static site builds](static-sites.md#what-sitesync-checks) describes the checks. The Claude artifact adapter reports all four limits and `"paths":"exact"`.
- `files: true` in `describe` (optional, `false` when missing) says the adapter's `pull` can send the files an `image` field names. A copy with `write` access to a collection that has an `image` field needs it: without it, `check --adapters` reports a problem, and `plan` and `pull` stop with exit 2 and say to give that copy `link` or `none` for the collection. `restore: true` (optional, `false` when missing) says the adapter takes a `restore` request; sitesync sends one to no other adapter. The Claude artifact adapter says both; see [Uploads from a Claude artifact](#uploads-from-a-claude-artifact).
- `checks_from: true` in `describe` (optional, `false` when missing) tells `apply` that `publish` checks the copy against the plan itself, so `apply` sends `publish` without asking for `status` first. An adapter that says it promises three things. Its `publish` reads the copy before its first write and answers `ok:false`, with no write, when the copy shows neither `from` nor `digest`. When the copy already shows `digest`, it writes nothing and answers the copy's address and host id. With `record: null`, it finds an earlier copy the way `status` does and never makes a second one. `apply` still asks for `status` before a `record` step and after every publish, and writes a record only for the digest `status` shows. The Claude artifact and ChatGPT Sites adapters say `checks_from: true`; for them it saves the agent one read of the host per publish.
- `row_schema: true` in `describe` (optional, `false` when missing) says a pull row may carry `schema`, the schema number the page stored with the row. sitesync refuses a page whose rows carry `schema` from any other adapter, and a `schema` that is not a positive integer. A `restore` request to such an adapter carries `schema`, the manifest's number, to store with each restored row. Once the manifest's `schema` is above 1, a copy with `write` or `form` access needs an adapter that says it; see [Schema numbers and migrations](rows.md#schema-numbers-and-migrations). The three adapters shipped with sitesync say `row_schema: true`.
- A pull row is `{"id":"…","at":"2026-12-14T15:04:05Z","author":{"id":"…","name":"…"},"schema":2,"fields":{…}}`. Only `id` is required. sitesync stamps the row with the copy's name, whatever the row says; see [Rows in git](rows.md#how-pull-merges).
- A pull request for a collection with `image` fields carries `images` and, for an `append` collection, `have`; a request for any other collection carries neither. `images` maps each `image` field to its `max_bytes`. `have` lists the host ids of the rows from this copy that git already holds, sorted. Send a row in `have` without its file, or leave it out: `pull` keeps git's version of it either way.
- In a pulled row, an `image` field holds the host's id for the upload, its `ref`, and the same pull carries the upload's bytes on a file line, `{"file":{"ref":"asset-1","sha256":"…","base64":"…"}}`. `ref` must match `[A-Za-z0-9._:-]{1,200}`; `sha256` is 64 lowercase hexadecimal digits of the bytes as sent; `base64` is the standard alphabet with padding, on one line with no spaces. Send each `ref` once, even when several rows name it; a file line may come on any page of the pull. sitesync refuses the whole pull when the bytes don't match `sha256`, or when one `ref` comes twice with different bytes. sitesync never builds a path from `ref` or `sha256`: it checks and rebuilds the image, names the file by its own hash, and writes that name into the row, as [Rows in git](rows.md#image-values) and [Security](security.md#uploaded-images) describe. A row whose `ref` has no file line, or whose file fails a check, is skipped with the reason, and the pull goes on. A file line no row names is counted and not written.
- A pulled `image` field may also hold the name of a file git already holds, `<sha256>.<ext>`, and then needs no file line. A restored row comes back this way.
- A skipped line, `{"skipped":{"id":"r2","reason":"…"}}`, names a row the adapter left out, such as one whose upload is missing, too large or not an image. `id` matches the same pattern as `ref`, and `reason` holds at most 4 KiB of text. A skipped row does not make the read incomplete, so the page can still say `complete: true`. In a `state` collection, git keeps its version of every skipped row.
- A list read is a pull request with `"lists": true`, sent only to an adapter that says `restore`, and never with `have`; `plan --restore` and `apply` make it. The answer holds the host's rows with each `image` field as the host stores it, and one line `{"list":{"author":"…"}}` for every reader whose list of the collection exists on the host, empty or not. It holds no file or skipped lines, and its last page says `"lists": true`. sitesync refuses the whole answer for a list line or `"lists": true` in an answer to any other pull, a reader listed twice, a file or skipped line, or a last page without `"lists": true`.
- A `restore` request asks the adapter to put rows back into the copy's store. `rows` are git's rows, as `data/<collection>.jsonl` holds them, all from this copy and each with an author id; write each one into its author's list of the collection, and refuse a reader whose list already exists. `key` is the same for every attempt at one plan step: build the host's idempotency keys from it. `restored` must equal the number of rows sent, but sitesync decides success by reading the host again afterwards. See [Restore a copy's rows](#restore-a-copys-rows).
- One pull adds at most 200 new files and 64 MiB of files, counted as sent, unless `pull` is given `--allow-large-files`, and never more than 256 MiB of files. A file line counts toward the 16 MiB line limit, so a field's largest `max_bytes`, 4 MiB, fits on one line.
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

### Keep the state outside the repository

A record of a private copy, such as a Claude artifact, holds the copy's id, and a work order holds raw tool results that can list every artifact or Site you own. To keep both out of your checkout, give `plan`, `apply`, `pull`, `check` and `resume` a state folder:

```sh
sitesync plan site --copy claude --state ~/.local/state/sitesync/sites/sam-reading-list/site
sitesync apply site ~/.local/state/sitesync/sites/sam-reading-list/site/plan.json \
  --state ~/.local/state/sitesync/sites/sam-reading-list/site
```

With `--state DIR`, the records are `DIR/records/<copy>.json`, and `SITE/records/` is ignored. Each copy's build is read from `DIR/dist/<copy>/`, because a ChatGPT build names its Site. The plan, the work orders with their saved results, and the publish stage are kept in `DIR` instead of `SITE/.sitesync/`, so `apply` writes nothing inside the checkout. sitesync refuses a `DIR` that is relative, passes through a symbolic link, lies inside the site's git working tree, or that a user other than its owner can write, and creates a missing one with mode 700. A work order records its state folder and `--default-branch`, so `sitesync resume ORDER` needs neither flag again.

`mise run demo:deploy` and `mise run live:test` always use a state folder; see [Make your own copy](make-your-own-copy.md).

### Restore a copy's rows

When a host loses the rows readers wrote on a copy, such as when the copy is published again to a new artifact, `sitesync plan --restore COPY` plans putting back the rows git holds from that copy, and `sitesync apply` runs the plan. The copy's adapter must say `restore: true` in `describe`. Of the adapters shipped with sitesync, only the Claude artifact adapter says it; see [Restore a Claude artifact's rows](#restore-a-claude-artifacts-rows).

```sh
sitesync plan site --restore claude
sitesync apply site site/.sitesync/plan.json
```

`plan --restore` makes a list read of each collection readers write on the copy and plans a collection only when git holds every row the host holds. It plans no row for a reader whose list exists on the host, and no row without an author id. It prints the record's address and `host_id`, every row each step would write, and why it planned nothing for a collection. Read that output before you run `apply`: a reader who removed all their rows on purpose looks the same as a lost list, and gets the rows back.

`apply` refuses the plan when the record's `host_id` changed since, or when the host holds anything other than the plan's rows plus some planned rows. It then sends only the rows the host still lacks, and reads the host again: the step fails unless the host holds exactly the plan's rows plus every planned row. A restore that stopped halfway runs again from the same plan.

A restore writes into the host's store, so its tools need more care than a publish's. List the store-writing tool under `tools.restore` in the adapters file, and only there; sitesync then allows it only in a `restore` during `apply`. Carry out the restore's work orders in an agent session that allows only the adapter's read tools and its restore tools, so an instruction hidden in a reader's row in a saved result cannot lead the agent to a publish or any other write.

## The agent step

Some hosts publish only through tools in an AI agent's session. An adapter for such a host answers `describe` with `"agent":true`, and may answer any request but `describe` with the tool calls it needs:

```json
{"ok":true,"needs":[{"tool":"list_sites","args":{"limit":50}}]}
```

sitesync checks each call against the adapter's `tools` in the adapters file. A `read` tool is allowed in every request, a `write` tool only in a `publish` during `apply`, and a `restore` tool only in a `restore` during `apply`. Any other call stops the command. A Claude operation that writes is a write wherever the adapters file lists it, and sitesync also checks its arguments; see [Claude operations](#claude-operations). A round holds at most 20 calls, and one request at most 10 rounds.

When the calls pass, sitesync writes a work order to `SITE/.sitesync/work/<id>/` (or `DIR/work/<id>/` with `--state DIR`), keeps its hash in `$XDG_STATE_HOME/sitesync/orders/<id>` (or `~/.local/state/sitesync/orders/<id>`), prints the calls, and exits with status 4. Its last line of output is a JSON object naming the order's folder and the adapters file the command loaded:

```text
call 1: list_sites {"limit":50}
{"order":"/home/sam/src/reading-list/site/.sitesync/work/3f2a…","adapters":"/home/sam/.config/sitesync/adapters.json"}
```

The agent then:

1. Reads the calls with `sitesync order show ORDER`, which prints one JSON object after the same hash check `resume` makes: `by`, the program that resumes the order; `agent`, `claude-code` or `codex`, whose tools the calls name; `adapters`, the adapters file the order was written with, or `null` for an order `sitesync-live` wrote for its own checks; and for each call its number `n`, `tool`, `args`, whether it is a `write`, and whether its result is still `missing`. A Claude operation's call also has `tools`, the tool each of Claude Code's tool sets makes it with.
2. Makes each missing call exactly as written.
3. Saves each call's raw output on standard input: `sitesync result ORDER N`. A call that failed is saved with `--failed`. Each result is saved once, up to 16 MiB, as UTF-8 text. `sitesync result ORDER N FILE` reads a file instead, but an agent should not write a result to a file.
4. Runs `sitesync resume ORDER --adapters FILE`, with the adapters file from the last line of the command that stopped, or `sitesync-live resume ORDER` when `by` is `sitesync-live`. When `resume` stops again, its own last line names the file for the next round.

`resume` refuses an order written with another adapters file than the one it loaded, before it starts any adapter, and names both files. A resume without `--adapters` loads the default file, so it is refused when the command that stopped was given another one. Pass the file from the exit line. Never pass the path the refusal or `order show` reads from the order: the order lives in a folder a pull request can change, so it must not choose which program runs. When you no longer have the exit line, run the command that wrote the order again.

Run every command of one order with the same `HOME` and `XDG_STATE_HOME`. An order whose hash is not in that folder is refused, and the refusal names the folder sitesync looked in; an order written by a sitesync from before the hash moved there is refused the same way, so run the command that wrote it again. [Security](security.md#a-work-orders-hash) explains why the hash lives outside the repository.

A work order names the program that resumes it, inside the part its hash covers. `sitesync resume` refuses an order that names `sitesync-live`, which writes orders during `demo:deploy` and `live:test`, and `sitesync-live resume` refuses one that names `sitesync`. The shipped skill `sitesync-agent-step` carries out these steps for Claude Code and Codex.

`resume` refuses an order that changed after sitesync wrote it. It checks the calls against the allowlist again, repeats every check `apply` makes for a publish, and sends the same request again with a `rounds` key:

```json
"rounds": [{"calls": [{"tool": "list_sites", "args": {"limit": 50}}],
            "results": [{"ok": true, "output": "…raw tool output…"}]}]
```

The adapter turns the results into its answer, or asks for another round. `resume` then continues the command where it stopped: a pull that needed the agent on its first page goes on to the next page and the next collection, and merges once at the end.

When a call has no saved result, `resume` lists the missing calls so the agent makes only those. When a write call has none, `resume` does not repeat it: it asks the adapter for `status` first, even one that says `checks_from`, and the adapter decides from that whether the write took place.

Keep each tool's output small enough to pass through an agent's context; ask for smaller pages if it is not. A call names files by path, such as the files in the publish folder, never by content.

## Test an adapter

The repository's tests drive sitesync through `sitesync-fake-adapter`, a program that answers from a script file. Its source, `crates/sitesync/src/bin/sitesync-fake-adapter.rs`, shows the script format, and `crates/sitesync/tests/adapters.rs` shows the answers sitesync accepts and refuses. The GitHub Pages adapter's tests, in `crates/sitesync-pages/tests/`, use a local bare repository in place of GitHub and a stand-in `gh`. The Claude artifact and ChatGPT Sites adapters' tests, in `crates/sitesync-claude/tests/` and `crates/sitesync-chatgpt/tests/`, act as the agent and answer each call from a stand-in host held in memory. The two adapters share `crates/sitesync-agent-step`, which reads requests and rounds and finds the JSON in a saved result; start there to write another adapter that works through an agent.
