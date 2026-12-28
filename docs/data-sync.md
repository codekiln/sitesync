# Pull rows on a schedule

A schedule can bring the rows readers write on a host into git while nobody is at a terminal. Each run pulls one copy's rows onto a branch with a fixed name, commits them, pushes the branch without force, and opens one pull request for you to review. A run that finds nothing new leaves nothing behind.

Two files do the work, and both are in this repository:

- [`docs/examples/data-sync.sh`](examples/data-sync.sh) is the script every schedule runs. Its first lines list its settings.
- [`docs/examples/data-sync.yml`](examples/data-sync.yml) is a GitHub Actions workflow that runs the script each night.

You can run the same script from cron or launchd on your own computer instead; see [A schedule on your own computer](#a-schedule-on-your-own-computer).

To publish each merge to every copy, the other direction, see [Deploy each merge to every copy](reconcile.md).

## What a run does

1. It takes a lock in the state folder. A second run that starts while the first holds the lock stops and changes nothing.

2. It refuses a checkout with uncommitted changes, and a sync branch that holds a commit an earlier run could not push. Push or remove that commit, then run again.

3. It fetches the default branch. When the remote already has the sync branch, the run starts from that branch and merges the default branch into it. Otherwise it starts a new branch from the default branch.

4. It runs `sitesync pull --from COPY --detailed-exitcode` and acts on the exit status:

   | Status | Meaning | What the run does |
   | --- | --- | --- |
   | 0 | A full copy of the host that changed no file. | Pushes nothing, opens no pull request, drops the merge it made in step 3, and ends as passed. |
   | 3 | A full copy of the host that changed at least one file. | Commits, pushes, opens a pull request if none is open, and ends as passed. |
   | 1 | Not a full copy: a collection's read was incomplete, such as a table past the host's row limit, or a row was skipped for its schema. | Commits and pushes the rows it read, and ends as failed so you look. |
   | 2 | An error. | Pushes nothing and ends as failed. |
   | 4 | The copy's adapter needs an AI agent, as a Claude artifact or a ChatGPT Site does. | Pushes nothing and ends as failed. Pull that copy from a terminal with an agent instead; [Agent permissions](agent-permissions.md) explains the route and why no schedule runs an agent. |

5. It commits with the message `🍱 chore(data): pull rows from COPY` and pushes with `git push`, never with force. When another run moved the branch in the meantime, the push is refused and the run fails, so no run overwrites another's commit. The refused commit stays in the checkout, and step 2 stops the next run until a person deals with it.

The branch name, the commit message and the rows files hold no time. `pull` writes the same rows files for the same host rows and the same commit whenever it runs, so two runs over the same host rows give the same files, and a run that finds nothing makes no commit.

## What a run prints

The script prints only its own status lines and what `sitesync pull` prints. For a site whose rows live in a data repository, `pull` prints counts and collection names, not row ids or values. The workflow uploads no artifact, and keeps the state folder, which holds work orders that can repeat a row, in the runner's temporary folder, which GitHub removes after the job.

## The GitHub Actions workflow

The workflow is for a data repository: the repository, often private, that holds a site's rows.

1. Copy `docs/examples/data-sync.yml` to `.github/workflows/data-sync.yml` in the data repository.

2. Set the values under `env`:

   | Name | What it holds |
   | --- | --- |
   | `SYNC_BRANCH` | The branch the rows go to. Keep it a fixed name. |
   | `SYNC_COPY` | The copy to pull from. The workflow sets up the GitHub Pages adapter, which reads [rows from issue forms](adapters.md#rows-from-issue-forms). |
   | `SYNC_DEFAULT_BRANCH` | The data repository's default branch. |
   | `APP_REPOSITORY`, `APP_SITE` | The repository that holds the site's code, and the site's folder in it. |
   | `APP_REV` | The app commit whose `sitesync.json` the pull checks rows against. Move it forward when the manifest changes. |
   | `DATA_ROOT` | The data root's folder in the data repository. |
   | `SITESYNC_REV` | The sitesync commit to build. sitesync, the Pages adapter and the script all come from it. |

3. Add the secret `SITESYNC_APP_READ_TOKEN`: a fine-grained token that can read only the app repository's contents and issues. The job's own token cannot read another private repository, and the Pages adapter needs a token even for a public one.

4. In the data repository's settings, let GitHub Actions create pull requests, and turn on deleting a branch when its pull request merges. Without the first, the run pushes the branch and then fails at the pull request; open it yourself.

The workflow names every action and every checkout by a commit, asks only to write contents and pull requests, and runs one sync at a time. Each token reaches only the step that uses it:

- The job's token pushes the branch and opens the pull request. git gets it from a credential helper set in that step's environment, and `gh` from `GH_TOKEN`. sitesync starts the adapter and its own `git` with only the environment the adapters file gives, so neither sees the token.
- The read token checks out the app and signs `gh` in for the Pages adapter, in a home folder of its own under the runner's temporary folder, because the adapter gives `gh` only `PATH` and `HOME`. It is never written to the adapters file or to the runner's own home folder, and the last step removes that home folder even when the run fails. A fine-grained token works for both the checkout and `gh`. `mise run ci` in sitesync checks each of these rules against the example, and fails when the file breaks one.

## A schedule on your own computer

Run the script at a fixed time against a clone of the repository that is used for nothing else, because the script moves that clone to the sync branch. Keep the state folder and the adapters file outside every clone.

The script's settings come from its environment. This wrapper, saved outside every repository as `~/.local/bin/data-sync-reading-list`, sets them for one site:

```sh
#!/bin/sh
export SYNC_SITE="$HOME/sync/reading-list-app/site/reading-list"
export SYNC_DATA="$HOME/sync/reading-list-data/reading-list"
export SYNC_STATE="$HOME/.local/state/sitesync/reading-list"
export SYNC_ADAPTERS="$HOME/.config/sitesync/adapters.json"
export SYNC_COPY=pages
export SYNC_PR=github
exec "$HOME/src/sitesync/docs/examples/data-sync.sh"
```

Leave out `SYNC_DATA` for a site whose rows live beside its code. `SYNC_PR=github` opens the pull request with `gh`; `SYNC_PR=none` pushes the branch only.

On Linux, a crontab line runs it each night at 05:41:

```text
41 5 * * * $HOME/.local/bin/data-sync-reading-list >> $HOME/.local/state/sitesync/reading-list.log 2>&1
```

On macOS, a launchd agent in `~/Library/LaunchAgents/` does the same with `StartCalendarInterval` set to hour 5 and minute 41. launchd starts no second copy of a job that is still running, and the script's lock stops a second run either way.

## What is tested

The tests in `crates/sitesync/tests/scheduled_sync.rs` check `pull --detailed-exitcode` for each status, and that two pulls on different days and in different time zones write the same files. The tests in `crates/sitesync/tests/data_sync_example.rs` check the workflow's rules, and run the script against a scripted adapter, a bare repository in place of GitHub and a stand-in for `gh`: new rows, new rows while a pull request is open, nothing new, nothing new while the default branch moved under an open pull request, a pull that is not a full copy, a copy that needs an agent, the same copy pulled afterwards from a terminal with an agent, a second run while one holds the lock, a branch another run moved, and the run after a refused push. No test runs the workflow on GitHub Actions or the crontab and launchd entries above.
