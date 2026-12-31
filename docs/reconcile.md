# Deploy each merge to every copy

A merged pull request is not yet deployed: each copy still shows the build it showed before. [`docs/examples/reconcile.sh`](examples/reconcile.sh) closes that gap. Each run builds the default branch's head, publishes it to every copy whose host shows another build, commits each copy's record, and reports each copy on GitHub as a deployment. A run with nothing to publish changes nothing, so a schedule can run it often.

Run it from cron, launchd or a CI job, on a clone of the repository used for nothing else, because the script moves that clone to the default branch's head. Its first lines list its settings.

## What a run does

1. It takes a lock in the state folder. A second run that starts while the first holds the lock stops and changes nothing.

2. It refuses a clone with uncommitted changes.

3. It fetches the default branch and moves the clone to its head. Merges that landed since the last run are deployed once, as the newest commit: after merges B and C, a run deploys C and never B. A revert is deployed like any other commit, so reverting C brings back B's build.

4. It runs the command in `RECONCILE_BUILD`, which must write `SITE/dist/<copy>/` for each copy.

5. For each copy in `RECONCILE_COPIES`, it runs `sitesync plan --copy COPY --detailed-exitcode` and acts on the exit status:

   | Status | Meaning | What the run does |
   | --- | --- | --- |
   | 0 | The host shows this build and the record matches. | Nothing. |
   | 3 | The host shows another build, or the record is missing or stale. | Claims the copy, runs `sitesync apply`, commits the record and pushes it. |
   | 4 | The copy's adapter needs an AI agent, as a Claude artifact or a ChatGPT Site does. | Marks the deployment as waiting for an agent, prints the work order, and pushes nothing. |
   | other | An error. | Stops, with that status. |

6. After `apply`, it commits only `SITE/records/COPY.json` with the message `🍱 chore(site): record the COPY copy of SITE` and pushes it to the default branch with `git push`, never with force. When a newer merge landed in the meantime, the push is refused, the run ends with status 2, and the next run deploys the newer commit. A site whose rows live in a data repository keeps its records there instead; see [A site whose rows live in a data repository](#a-site-whose-rows-live-in-a-data-repository).

The run ends with status 0 when every copy shows the head and its record is pushed, 4 when a copy waits for an agent and none failed, and 2 for the lock, a dirty clone, another run's claim or a refused push.

A run that reaches the copies prints one last line that lists each copy by what happened to it, with `none` for an empty list:

```text
reconcile: deployed: pages; queued: claude; current: none
```

A deployed copy was published and its record pushed. A queued copy waits for an agent session, and nothing was published or pushed for it. A current copy already showed the head. The line is the same with `RECONCILE_DEPLOYMENTS=none`, so a private copy that reports nothing to GitHub can still tell a deploy from a copy that waits.

## Stamp each build

Add `sitesync stamp` to `RECONCILE_BUILD`, so each copy carries its source commit, version and changelog, and a changelog page its readers can open, as [Stamp each build with its version](static-sites.md#stamp-each-build-with-its-version) describes. The stamp names the last commit that changed the site, not the head, so a merge that leaves the site alone builds the same digest and the run publishes nothing for it. For this repository's demo sites:

```sh
export RECONCILE_BUILD="mise run site:build --stamp sitesync"
```

The clone needs full history, which a plain `git clone` has.

## A site whose rows live in a data repository

For a site whose manifest names `data`, as [A data repository](data-repository.md) describes, give the script the data root:

| Setting | What it holds |
| --- | --- |
| `RECONCILE_DATA` | The data root, absolute, in a clone of the data repository used for nothing else. |
| `RECONCILE_DATA_DEFAULT_BRANCH` | The data repository's default branch. Default `main`. |
| `RECONCILE_DATA_REMOTE` | The data clone's remote. Default `origin`. |

With `RECONCILE_DATA` set, a run also does these things:

- It refuses a data clone with uncommitted changes, fetches the data repository's default branch and moves the data clone to its head, as it does for the code.
- It runs `sitesync export` before the build, and gives `plan` and `apply` `--data` and `--state RECONCILE_STATE`. The build must read rows only from `RECONCILE_STATE/export/` and write each copy to `RECONCILE_STATE/dist/<copy>/`, because sitesync reads a build of such a site there.
- It keeps each copy's record in the data repository, at `records/<copy>.json` in the data root. Before `plan`, it copies that record into the state folder, where sitesync reads records, and removes a state record the data repository lacks, so a new runner with an empty state folder sees what is published. After `apply`, it commits only that file in the data clone with the usual message and pushes it to the data repository's default branch without force. Nothing is pushed to the code repository. A record names a copy's address, so it stays in the data repository, which is the private one.
- Its GitHub statuses carry no address, because GitHub shows a status's address to everyone who can read the code repository. `RECONCILE_ADDRESSES` defaults to `none` for such a site, and the run refuses `record`.
- A commit that lands only in the data repository and changes a published collection changes the export and the build's digest, so the run publishes it as it publishes a code merge. Its statuses go to the GitHub deployment for the code commit, which the run reuses; the run writes no data commit to GitHub.
- A claim also names the data commit, and a claim in progress holds off a run only when it names the same code commit and the same data commit.
- When a row merges into the data repository after the run fetched it, the push of the record is refused: the run posts `error`, releases its claim and exits 2, and the next run publishes the newer rows.

A copy that needs an agent behaves as it does for any site: its deployment stays `queued` and nothing is pushed to either repository. After the agent session, the next run finds the host showing the build, plans only a record step, and pushes the record to the data repository.

A wrapper for such a site, with made-up paths:

```sh
#!/bin/sh
export RECONCILE_SITE="$HOME/sync/recipes-app/site/recipes"
export RECONCILE_DATA="$HOME/sync/recipes-data/recipes"
export RECONCILE_COPIES="pages claude"
export RECONCILE_STATE="$HOME/.local/state/sitesync/reconcile-recipes"
export RECONCILE_ADAPTERS="$HOME/.config/sitesync/adapters.json"
export RECONCILE_BUILD='mise run site:build --site site/recipes --out "$RECONCILE_STATE/dist" --export "$RECONCILE_STATE/export"'
export RECONCILE_REPOSITORY="example-owner/recipes-app"
exec "$HOME/src/sitesync/docs/examples/reconcile.sh"
```

## Claims: one machine publishes a copy

A laptop and a CI job can both run the script. Before `apply`, a run claims the copy by pushing a new commit to `refs/sitesync/claims/SITE/COPY`. The commit names the site, the copy and the commit being deployed, and its parent is the claim the run fetched when it started. When another run pushed a claim after that fetch, git refuses this run's push as a non-fast-forward, and this run publishes nothing to that copy.

A run that finds a claim for the same commit that is not yet released, and is younger than `RECONCILE_CLAIM_SECONDS` (one hour by default), stops that copy: another run is publishing it. Each run releases its claim when the copy succeeds or fails. A run that was killed leaves its claim until the hour passes, and a newer commit is never held off by it.

A killed run also leaves its lock folder, `reconcile.lock` in the state folder. Check that no run is going, then remove the folder.

## Deployments on GitHub

With `RECONCILE_DEPLOYMENTS=github`, the default, the script reports each copy as a [GitHub deployment](https://docs.github.com/en/rest/deployments/deployments) in the environment `SITE/COPY`, such as `reading-list/pages`, through `gh`. It needs `RECONCILE_REPOSITORY` as `owner/name`, and `gh` signed in to an account that can write deployments.

| State | When |
| --- | --- |
| `queued` | The run claimed the copy, or the copy waits for an agent: the description then says "needs an agent session". |
| `in_progress` | `apply` is running. |
| `success` | The record is on the default branch. The status links to the copy's address, unless `RECONCILE_ADDRESSES` is `none`. |
| `error` | `apply` failed, or the record's push was refused. |

The run uses one deployment per copy and commit, and a rerun adds to it, so a run after a failure or an agent session does not start another. A run with nothing to publish calls `gh` no time. `RECONCILE_DEPLOYMENTS=none` reports nothing, for a repository that is not on GitHub.

For a copy whose address should stay private, set `RECONCILE_ADDRESSES=none`: the run still reports each state, but the `success` status links nowhere. A site whose rows live in a data repository always reports this way, since its records, which hold the addresses, stay in the data repository.

sitesync itself never calls GitHub: only the script does.

## A copy that needs an agent

A Claude artifact or a ChatGPT Site can be reached only from an AI agent's session, so the script cannot publish it alone. The run leaves that copy's deployment `queued` with "needs an agent session", prints the work order, and pushes nothing for the copy. Carry out the work order from an agent session that has the `sitesync-agent-step` skill, as [The agent step](adapters.md#the-agent-step) describes, then commit and push the record it writes. The script starts no agent.

## Set it up on your own computer

Keep the state folder and the adapters file outside every clone, and ignore the build and plan folders in the repository's `.gitignore`, because the script refuses a clone with changes:

```text
dist/
.sitesync/
```

This wrapper, saved outside every repository as `~/.local/bin/reconcile-reading-list`, sets the settings for one site:

```sh
#!/bin/sh
export RECONCILE_SITE="$HOME/sync/reading-list-app/site/reading-list"
export RECONCILE_COPIES="pages claude"
export RECONCILE_STATE="$HOME/.local/state/sitesync/reconcile-reading-list"
export RECONCILE_ADAPTERS="$HOME/.config/sitesync/adapters.json"
export RECONCILE_BUILD="mise run site:build"
export RECONCILE_REPOSITORY="example-owner/reading-list-app"
exec "$HOME/src/sitesync/docs/examples/reconcile.sh"
```

Run it from cron or launchd every few minutes, as [Pull rows on a schedule](data-sync.md#a-schedule-on-your-own-computer) shows for the data-sync script.

The build runs code from the default branch with the run's access to the adapters and to GitHub. Run the script only for a repository whose default branch takes changes through review.

## Limits

- The script stops at the first copy that fails, so the copies after it wait for the next run.
- When a record's push is refused, the local commit of that record is dropped at the next run, which writes the record again from the newer head.

## What is tested

The tests in `crates/sitesync/tests/reconcile_example.rs` run the script against a scripted host, a bare repository in place of GitHub and a stand-in for `gh`: a first merge, a rerun, two merges with no run between them, two runs started together, a run that finds a claim in progress, a run stopped after the publish, a copy that needs an agent, a revert, a held lock, a clone with changes, and a merge outside a stamped site, which publishes nothing. For a site whose rows live in a bare data repository, they also run a first publish, a rerun, a rerun with an empty state folder, a code merge, a row merged into the data repository alone, a claim for older rows, a claim for the same rows, two runs started together, a copy that needs an agent, a refused push to the data repository, and a data clone with changes. They also check that the script pushes without force and lists every setting it reads, that a site with data sends GitHub no address, and that `RECONCILE_ADDRESSES=none` sends statuses only.

The tests whose names start with `synthetic_` run the script as a private copy would: `RECONCILE_DEPLOYMENTS=none`, a Pages copy on the fake host, a Claude copy that stops at a work order, and a data repository that holds a published collection and a private one. They check that the build reads rows only from the export, which leaves out the private collection; that a row merged into the data repository alone publishes a new build whose stamp names the same source commit and version; and that the last line reports the Claude copy as queued, with no publish and no record, apart from the Pages copy, which is deployed and recorded. Two of them break the setup on purpose, a build that also reads the private rows from the data clone and a copy of the script that reports a queued copy as deployed, and check that the same checks then report the problem.

No test runs the script against a real host or GitHub. Run them with `cargo test -p sitesync --test reconcile_example`; `mise run ci` runs them too.
