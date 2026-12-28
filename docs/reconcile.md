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

6. After `apply`, it commits only `SITE/records/COPY.json` with the message `🍱 chore(site): record the COPY copy of SITE` and pushes it to the default branch with `git push`, never with force. When a newer merge landed in the meantime, the push is refused, the run ends with status 2, and the next run deploys the newer commit.

The run ends with status 0 when every copy shows the head and its record is pushed, 4 when a copy waits for an agent and none failed, and 2 for the lock, a dirty clone, another run's claim or a refused push.

## Stamp each build

Add `sitesync stamp` to `RECONCILE_BUILD`, so each copy carries its source commit, version and changelog, as [Stamp each build with its version](static-sites.md#stamp-each-build-with-its-version) describes. The stamp names the last commit that changed the site, not the head, so a merge that leaves the site alone builds the same digest and the run publishes nothing for it. For this repository's demo sites:

```sh
export RECONCILE_BUILD="mise run site:build --stamp sitesync"
```

The clone needs full history, which a plain `git clone` has.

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
| `success` | The record is on the default branch. The status links to the copy's address. |
| `error` | `apply` failed, or the record's push was refused. |

The run uses one deployment per copy and commit, and a rerun adds to it, so a run after a failure or an agent session does not start another. A run with nothing to publish calls `gh` no time. `RECONCILE_DEPLOYMENTS=none` reports nothing, for a repository that is not on GitHub.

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

- A site whose manifest says `data` keeps its records in the state folder, outside git, so this script does not handle it: `plan` exits 2 for it.
- The script stops at the first copy that fails, so the copies after it wait for the next run.
- When a record's push is refused, the local commit of that record is dropped at the next run, which writes the record again from the newer head.

## What is tested

The tests in `crates/sitesync/tests/reconcile_example.rs` run the script against a scripted host, a bare repository in place of GitHub and a stand-in for `gh`: a first merge, a rerun, two merges with no run between them, two runs started together, a run that finds a claim in progress, a run stopped after the publish, a copy that needs an agent, a revert, a held lock, a clone with changes, and a merge outside a stamped site, which publishes nothing. They also check that the script pushes without force and lists every setting it reads. No test runs it against a real host or GitHub.
