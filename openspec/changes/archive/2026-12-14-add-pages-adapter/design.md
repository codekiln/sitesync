# Design

## Context

See `proposal.md` for why. The core (`crates/sitesync-sdk`, `crates/sitesync`) already speaks the adapter protocol described in `docs/adapters.md` and `openspec/specs/adapter-protocol`: it starts an adapter with no shell, no arguments, the folder `/` and only the environment the user's adapters file gives, sends one request line, and reads strict JSON answers. `plan` asks each copy for `status`; `apply` stages the planned build under `SITE/.sitesync/stage/<copy>/` and sends `publish` with `dir`, `digest` and `from`; `pull` asks for every page of each collection whose access on the copy is `write` or `form`.

The demo site (`site/`) has three demos, `chat`, `game` and `docs`, each a sitesync site with copies `claude`, `chatgpt` and `pages`. They load `sitesync.json` and `data/*.jsonl` at run time and share `site/shared/` through `../shared/` links. `site/index.html` is a plain page. Today `.github/workflows/pages.yml` uploads `site/` with GitHub's Pages actions; the repository's Pages source is "GitHub Actions", and the `github-pages` environment allows deployments from `main` only. Four issue forms in `.github/ISSUE_TEMPLATE/` apply only the label `sitesync row`, and their field labels differ from the manifest's field names (the chat form's `Message` is the field `text`).

## Goals / Non-Goals

**Goals:**

- An adapter that needs nothing but `git`, `gh` and its environment, so a scheduled job or a person's laptop can run it the same way.
- One Pages site holds several sitesync sites without one site's publish touching another's files.
- A reader's issue cannot do more than add its own row to the collection its form names, and cannot stop other rows from arriving.
- Tests run with no network.

**Non-Goals:**

- A custom domain's DNS, or repository settings. The adapter never changes settings; the one-time Pages switch (decision 11) is done by hand.
- Writing to issues (closing, labelling or commenting after a pull).
- Uploaded files in issue bodies, checkboxes in forms, or `state` collections, which a form cannot change (the manifest already refuses `form` on a `state` collection).
- Waiting for GitHub's Pages build to finish. `status` reports the branch, which is what the adapter controls.
- What a demo does with a row. The document editor's `doc-edit` form lets a reader suggest `replace` or `remove`; how the page shows such an edit is the demo's own rule and does not change here.

## Decisions

### 1. A separate crate and program

`crates/sitesync-pages` holds a library (the logic, so tests can call it) and the binary `sitesync-pages`. It depends on `sitesync-sdk` for the strict JSON reader and writer, SHA-256, the build digest's limits and the protocol's patterns, and on nothing else; `#![forbid(unsafe_code)]`; no build script. `mise run deps:check` allows the three workspace crates.

- Why: the CLI crate holds no logic (AGENTS.md), and the SDK's promise is that it opens no network connection. The adapter is the only place that does.
- Alternative: a `[[bin]]` in the CLI crate like `sitesync-fake-adapter`. Rejected because the adapter has real logic that needs its own unit tests.

### 2. Configuration

Every value comes from the environment the adapters file gives:

| Name | Meaning | Rule |
| --- | --- | --- |
| `SITESYNC_PAGES_REPO` | `owner/name` on GitHub | `[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}`, no part starting with `-` or `.` |
| `SITESYNC_PAGES_BRANCH` | the Pages branch, default `gh-pages` | `[A-Za-z0-9._-]{1,100}`, not starting with `-` or `.`, no `..`, not ending in `.lock` |
| `SITESYNC_PAGES_WORK` | a folder for the adapter's own repository | absolute, no `.` or `..`, and see below |
| `SITESYNC_PAGES_ROOT_SITE` | the site published at the branch's top level | a sitesync name, optional |
| `SITESYNC_PAGES_URL` | the Pages address, for a custom domain | the core's address rules, ending in `/`, optional |
| `PATH`, `HOME` | so `git` and `gh` find themselves and their credentials | |

- Every value that reaches an argument list is checked first, so none can start with `-`, and options come before `--` where git accepts it.
- The work folder is created with mode `0700` when missing. The adapter refuses it when it is a symbolic link, is not a folder, can be written by group or others, or belongs to another user (checked by comparing its owner with the owner of a file the adapter creates in it). It holds a bare repository, `repo.git`, so there is no working tree in which a file could be planted.
- The remote is `https://github.com/<repo>.git`. `SITESYNC_PAGES_REMOTE`, an absolute path to a local repository, replaces it; it exists for the tests and is left out of the user docs. The repository name still decides the address and the issues.
- The address is `SITESYNC_PAGES_URL`, or else derived from the name: `https://<owner, lowercased>.github.io/<name>/`, or `https://<owner, lowercased>.github.io/` when the name is `<owner>.github.io`. A site's address is that plus `<site>/`, or that alone for the root site. This deviates from asking `gh api repos/{repo}/pages`: `status` and `publish` then need no API call, and a custom domain is one line of configuration.
- `host_id` is `<owner>:<name>:<branch>:<site>`, which matches `[A-Za-z0-9._:-]`.

### 3. The branch layout

- Site `S` lives in folder `S/`; the root site lives at the top level. The site name is checked with the core's name rule again, so it cannot be `..`, hold a `/`, or start with `.`.
- `S/.sitesync-digest` (or `.sitesync-digest` at the top for the root) holds the published digest and a newline. It says the folder is a sitesync copy.
- The root site also owns `.sitesync-root`, which lists the top-level names its last publish wrote, one per line. The root's files are exactly the entries under those names. Branch content alone never decides what the root may replace: a site folder whose marker someone deleted is still not in the list, so a root publish leaves it alone.
- The adapter writes an empty `.nojekyll` at the top when it is missing, so GitHub serves files as they are. `.nojekyll`, `CNAME` (which GitHub writes for a custom domain) and the markers belong to no site's digest and are never removed.
- A build is refused when it holds a file named `.sitesync-digest` anywhere, or, for the root, a top-level `.sitesync-root`, `.nojekyll` or `CNAME`.
- Clashes are refused both ways: a site whose folder name is in the root's list, a root build whose top-level name is already on the branch and not in the root's list, and a site whose folder name is a file at the top.

### 4. Reading the branch

1. `git ls-remote --exit-code --heads -- <remote> refs/heads/<branch>`. Exit status 2 means no such branch. Any other failure answers `ok:false`. Otherwise exactly one line must name exactly `refs/heads/<branch>` with a 40 or 64 digit hexadecimal id.
2. `git fetch --no-tags --depth=1 -- <remote> +refs/heads/<branch>:refs/sitesync/tip-<id>` with `transfer.fsckObjects=true`, where `<id>` is unique to the request. The fetched commit is the observed tip; the temporary ref is deleted afterwards.
3. `git ls-tree -r -z --full-tree <commit>`. Every path is checked: no empty part, no `.` or `..`, no part named `.git` in any case, no control character. Only modes `100644` and `100755` are files; a symbolic link (`120000`) or a submodule (`160000`) inside a site answers `ok:false`.
4. The site's blobs are read with one `git cat-file --batch` process, up to the build digest's limits (10,000 files, 64 MiB), and digested with the core's formula.

`status` answers:

- no branch, or no marker for the site: `live: null`;
- a marker that is not `sha256:`, 64 lowercase hex digits and a newline, or a root marker without a valid `.sitesync-root`: `ok:false` naming the file. The adapter alone writes these, so a bad one means someone edited the branch, and guessing would hide it;
- otherwise the computed digest, not the marker's, with the address and host id. A file changed by hand on the branch then shows as a different digest, and `plan` lists a publish that puts the build back.

`record` is ignored: the folder name and marker find the copy, as the protocol asks of `status` with `record: null`.

### 5. Publish builds a commit without a checkout

1. Read the branch as in decision 4, keeping the observed tip.
2. Refuse when the site's digest on that tip differs from `from` (both may be null). Refuse when `from` is null and the site's folder exists without a marker. Refuse the clashes of decision 3.
3. Read the staging folder once: walk it, refusing links and other non-regular files and the reserved names, read each file into memory, and refuse when the digest of those bytes differs from the request's `digest`. Write each file's bytes with `git hash-object -w --stdin`.
4. Take the tip's entries, drop the site's own (for the root, those under the names in `.sitesync-root`), add the new files as mode `100644`, the marker, `.sitesync-root` for the root, and `.nojekyll` when missing. Load them into a fresh index file in the work folder, created exclusively and removed afterwards, with `git update-index -z --index-info`, then `git write-tree`.
5. Digest the site's files in the new tree as `status` does, reading the blobs back from git, and refuse unless it equals `digest`. What is pushed is then exactly what was planned, even if the staging folder changed during the publish.
6. `git commit-tree` with the tip as parent (none when the branch is new), the message `Publish <site> <digest>`, and the fixed identity `sitesync-pages <sitesync-pages@users.noreply.github.com>`, so no personal name or address enters the branch.
7. `git push --no-verify -- <remote> <commit>:refs/heads/<branch>`, never with force. When git reports the push rejected as not a fast-forward, go back to step 1 once; `from` is checked again against the new tip. Any other failure, or a second rejection, answers `ok:false`.
8. Answer the address and host id.

- Every `git` call adds `-c core.hooksPath=/dev/null -c gc.auto=0 -c core.autocrlf=false -c commit.gpgsign=false -c transfer.fsckObjects=true -c fetch.fsckObjects=true -c protocol.allow=never -c protocol.https.allow=always -c protocol.file.allow=always -c http.followRedirects=false`, and the environment adds `GIT_TERMINAL_PROMPT=0` so a missing credential fails instead of waiting.
- Why plumbing: no checkout means no file on disk can be a symbolic link planted by someone else, no hooks run, and file names never become paths on disk.
- Concurrent requests use separate index files and refs, so they cannot corrupt each other; git refuses a push that is not a fast-forward.

### 6. Pull reads issues through `gh`

1. Find the template: fetch the remote's `HEAD` (the default branch) as in decision 4, list `.github/ISSUE_TEMPLATE/*.yml` and `*.yaml`, and read each file's top-level `labels:` line, which must be a one-line list to count. Exactly one template must apply all three labels `sitesync row`, `site:<site>` and `collection:<collection>`; none or two answer `ok:false`. Only that template is parsed in full (decision 7).
2. Read one page: `gh api --method GET repos/<repo>/issues -f state=all -f labels=<the three labels> -f sort=created -f direction=asc -f per_page=100 -f page=<n> --jq <expr>`. The expression keeps only the page's length and, for each item, `number`, `created_at`, `body`, `user.id`, `user.login` and whether it is a pull request. `--jq` keeps GitHub's floats and unknown keys out of the strict reader.
3. Map each issue to a row (decision 8). A pull request is dropped. An issue whose account was deleted (`user` is null) gives a row without `author`.
4. The cursor is the next page number. A page shorter than 100 ends the read with `cursor: null, complete: true`.

- `gh` gets only the adapters file's `PATH` and `HOME` and `GH_PROMPT_DISABLED=1`, so it uses the token it stored with `gh auth login`.
- Row `id` is the issue number, `at` its `created_at`, `author` `{"id": "<user.id>", "name": "<login>"}`. The core stamps the copy and checks every field.
- Why labels and not titles: a reader can change a title; only a template, or someone with triage access, applies labels. GitHub drops a template's label that the repository lacks, so the labels are created once (task 5.2).
- An issue edited after its row was merged gives the same id again; the core's `append` merge keeps the row git holds and ignores the new text.
- Pages by number in creation order suit an `append` collection: new issues land on later pages. An issue deleted or relabelled during a read can shift one issue onto a page already read; the next pull reads it, and the merge keeps rows by id, so nothing is doubled.

### 7. The template subset

A line-based reader accepts only:

- top-level keys `name`, `description`, `title`, `labels`, `assignees`, `body`;
- `labels` and `assignees` as a one-line flow list of double-quoted strings with no backslash;
- under `body`, items that start with `- type:` (`markdown`, `input`, `textarea`, `dropdown`), with `id`, `attributes` and `validations`; under `attributes`, `label`, `description`, `placeholder`, `value`, `options`, `default`; under `validations`, `required`;
- dropdown `options` as a block list of scalars;
- scalars that are plain, single-quoted, or double-quoted with no backslash, and `|` or `>` block scalars, which are skipped by indentation;
- indentation in steps of two spaces, comment lines and blank lines.

It refuses tabs, `&`, `*`, `!`, `{` and `[` at the start of a value other than a label list, `---`, a key outside the list, `render` (GitHub wraps that answer in a code block), `multiple`, an input, textarea or dropdown without `id` or `label`, two elements with one label, and every other type, such as `checkboxes`. A refusal answers `ok:false` with the file and line, since the template is the maintainer's file and a broken one should stop the pull.

### 8. Mapping an issue body

GitHub writes a form's answers as `### <label>`, a blank line, the value, a blank line, for each non-markdown element in template order, and `_No response_` for an empty answer. The adapter:

- refuses a body over 65,536 bytes, and turns `\r\n` into `\n`;
- walks the lines; text before the first heading must be blank; a line that starts with `###` and a space must be the next expected label, else the issue is skipped;
- needs every expected label, in order;
- takes each value as the lines between its heading and the next, trimmed of blank lines at both ends; `_No response_` means no field;
- for an `input`, refuses a value with a line break; for a `dropdown`, refuses a value that is not one of its options;
- gives fields keyed by the element's `id`.

A skipped issue writes its number and the reason to standard error and gives no row; the other issues still give rows. Why skip and not fail: any reader can edit their issue's body, so one reader must not be able to stop every pull. Why not try harder: a value that holds a line equal to a later label is ambiguous, and the form itself never writes extra headings. Control characters and field rules are left to the core, which already skips such rows and says why.

### 9. The demo site's builds

A mise task `site:build` builds every site under `site/`: for each folder with `sitesync.json`, it removes `dist/pages/`, copies the site's files except `dist/`, `records/` and `.sitesync/` (and, for `site/` itself, only `index.html` and `sitesync.json`), copies `site/shared/` to `dist/pages/shared/`, and rewrites `../shared/` to `shared/` in `.html`, `.js` and `.css` files. It fails when a file still loads anything from `../`. A link to the home page (`href="../"`) stays, since it is navigation within the same Pages site. `dist/` is added to `.gitignore`, so `plan` sees a clean checkout; `.sitesync/` ignores itself.

`site/sitesync.json` makes the home page a sitesync site named `home` with copies `["pages"]` and no collections, which the manifest rules already allow. `site:check` checks it too. The deploy sets `SITESYNC_PAGES_ROOT_SITE=home`.

### 10. `plan --copy`

`plan` asks every copy's adapter, and digests every copy's build, so a job that can publish only the `pages` copy cannot plan a demo whose manifest also lists `claude` and `chatgpt`. `sitesync plan --copy COPY`, given once per copy, plans only those copies. A name that is not a copy is refused. A plan that stops for an agent keeps the list in its work order, so `resume` plans the same copies. `apply` already acts only on the plan's steps. This is the one change to the core.

### 11. The workflow

`.github/workflows/pages.yml` runs on a push to `main`, `workflow_dispatch` and a daily schedule, only when `github.ref` is `refs/heads/main`, in one job with `contents: write` and the concurrency group `pages`:

1. Check out with `persist-credentials: false`; check that `HEAD` equals a fresh `origin/main`, so a re-run of an old run publishes nothing old; install the toolchain; `cargo build --locked --release`; `mise run site:check`; `mise run site:build`.
2. Copy `sitesync-pages` to `$HOME/.local/bin/` (mode 755) and write `$HOME/.config/sitesync/adapters.json` with `pages` → that path and the environment `PATH`, `HOME`, `SITESYNC_PAGES_REPO`, `SITESYNC_PAGES_WORK=$HOME/.cache/sitesync-pages`, `SITESYNC_PAGES_ROOT_SITE=home`, and a `git` entry with `PATH` and `HOME`. The file and program live outside the checkout, as the core requires.
3. Only now, after the build, log `gh` in with the job's `GITHUB_TOKEN`, passed in a step variable other than `GH_TOKEN` (`gh auth login --with-token`), and `gh auth setup-git`, so `git` pushes through `gh`'s stored token. The token is never in the adapters file, and no repository script runs after it is stored.
4. For each site (`site/chat`, `site/docs`, `site/game`, `site`): `sitesync plan SITE --copy pages --detailed-exitcode`, capturing exit status 3 without tripping `set -e`; on 3, `sitesync apply SITE SITE/.sitesync/plan.json --default-branch main`, then commit `SITE/records/` locally. `plan` refuses a checkout with uncommitted changes, so each site's records are committed before the next site's plan. The local commit moves `main`, which stays the tip of the default branch for the next `apply`.
5. Push the record commits to `main` with a plain push. A rejected push fails the job instead of rebasing: a newer commit on `main` starts its own run, which writes the records. A push made with `GITHUB_TOKEN` starts no new workflow run, so the records commit does not loop.
6. When the Pages source is the branch (`build_type` is `legacy`), ask GitHub to build it (`POST repos/<repo>/pages/builds`, which needs `pages: write`), wait for the build, then check that each site's address answers 200.
7. Whatever happened, log `gh` out and remove its stored token and the `git` credential setting.

The scheduled run prints nothing and pushes nothing when every copy is current. `main` has no branch protection today; if it gains some, the records step must open a pull request instead.

### 12. Switching the Pages source

The merge leaves the current Pages deployment serving. After the new workflow's first run has pushed `gh-pages` with all four sites, the maintainer's agent allows `gh-pages` in the `github-pages` environment's deployment branches, switches the source with `gh api -X PUT repos/<repo>/pages -f build_type=legacy -f source[branch]=gh-pages -f source[path]=/`, runs the workflow once more so it requests a build, and checks that `/`, `/chat/`, `/game/` and `/docs/` answer 200 and serve the files on the branch. The site is never without a deployment.

## Risks / Trade-offs

- [A reader floods the forms] → Each issue is one row checked by the core; the maintainer removes `sitesync row` from an issue to keep it out of the next pull, and rows reach `main` only through a pull request, since `pull` refuses the default branch.
- [Someone with push access edits `gh-pages` by hand] → `status` computes the digest from the files, so the next plan puts the build back; a bad marker stops the plan with a message. A ruleset that blocks force pushes and deletion on `gh-pages` would add protection; it is a repository setting, so this change only recommends it.
- [The token in `~/.config/gh` on the runner] → It lives for the job only, is scoped by the job's permissions, and is stored after every repository script has run. The adapter runs as the same user and could read it anyway; the adapters file holds no token.
- [The sites share one browser origin] → A script on one site can read another's storage. The demos are all the maintainer's; the docs say to give unrelated sites separate repositories.
- [Page-number pagination can miss an issue during a read] → Only for an `append` collection; the next pull reads it.
- [A deviation: the address is derived, not read from the Pages API] → A custom domain sets `SITESYNC_PAGES_URL`. The tests cover both.
- [GitHub's Pages build lags the push] → `status` reports the branch; the workflow's last step checks the served pages.

## Migration Plan

1. Merge: the workflow publishes `gh-pages` and commits the records; the old deployment still serves.
2. Switch the Pages source to `gh-pages` (decision 12) and check the four addresses.
3. Rollback: switch the source back to "GitHub Actions" and restore the old workflow from git history.

## Design review

Three reviews ran against this design before implementation, with GPT 6.2 Sol, Fable and Gemini; the Gemini review needed a second try after a network failure. Their findings changed:

- the work folder's checks and the bare repository (decision 2);
- the exact `ls-remote` check, the shallow fetch with object checks, and the caps on branch content (decision 4);
- reading the staging folder once and checking the new tree's digest before the push (decision 5);
- `.sitesync-root`, reserved names and two-way clash checks, so branch content never decides what the root may replace (decision 3);
- `plan --copy`, without which the workflow could not plan a demo (decision 10);
- the workflow's branch condition, the check against `origin/main`, the token stored only after the build, the failed push instead of a rebase, and the build request (decision 11);
- allowing `gh-pages` in the `github-pages` environment before the switch (decision 12);
- refusing `render`, the one-line `labels:` rule, template files that are links, and rows without an author (decisions 6 and 7);
- `git` limited to the `https` and local-file transports with no redirects, a host id checked against its 200-character limit, and the token removed from the runner at the end of the job (decisions 5 and 11).

Findings not taken, and why:

- Split the build and the publish into two jobs: the repository has no third-party crate and no build script, and the token is stored only after the build, so a second job adds an artifact hand-off without removing a reader of the token.
- Send the records to `main` through a pull request: `main` has no protection, records hold no reader data, and the issue asks for a plain commit. Decision 11 says what changes if protection is added.
- Keep the Pages source on Actions and deploy an artifact of `gh-pages`: the point of the change is that `sitesync apply` publishes; decision 11 requests the branch build explicitly, and decision 12 checks the served files.
- A JSON mapping instead of reading the issue form templates: the templates are what GitHub shows the reader, so reading them keeps the two from drifting; the subset is small and refuses anything else.
- Drop the daily schedule: issue #38's done-condition is a scheduled `plan` that prints nothing.
- Cursor pagination through GraphQL: page numbers suit an `append` collection, and the merge keeps rows by id (decision 6).
- Run every site's plan at the same commit and commit the records once: `apply` checks that `HEAD` is the tip of `main`, which a local records commit keeps true, and one commit per site keeps each plan's checkout clean (decision 11).

## Implementation notes

- The adapter answers a push as rejected, and tries once more, only when git's message holds `[rejected]`, `non-fast-forward`, `fetch first` or `stale info`. A `[remote rejected]` from a server hook is an error.
- The clash checks run before the check for a folder without a marker, so a site whose name the root owns is told so.
- The work folder's owner is checked by creating a file in it and comparing owners, since the standard library cannot read the process's user id.
- The tests stand a local bare repository in for GitHub through `SITESYNC_PAGES_REMOTE`, and a shell script named `gh` on the adapter's `PATH` answers `gh api` from files. The end-to-end test runs the `sitesync` program built beside the adapter, so it needs `cargo test --workspace`.
- `mise run site:build` fails when a built file loads anything from `../`; a link back to the home page (`href="../"`) is allowed.
