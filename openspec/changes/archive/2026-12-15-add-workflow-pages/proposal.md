# Proposal

## Why

`sitesync-pages` publishes by pushing a build to a branch that GitHub Pages serves. A repository whose Pages site a GitHub Actions workflow deploys cannot use it: sitesync can neither check nor publish that Pages copy, so `plan` never shows "nothing to do" for every copy. Switching such a repository to branch deploys changes how every site in it is published. See issue #70.

## What Changes

- `sitesync-pages` gains a workflow mode, chosen with `SITESYNC_PAGES_MODE=workflow` and the deploy workflow's file name in `SITESYNC_PAGES_WORKFLOW`. Branch mode stays the default and is unchanged.
- The deploy workflow records what it deployed: it runs a new command, `sitesync-pages digests`, on the folders it uploads, and saves the result as a small artifact of the same run. Each site's digest is computed the way sitesync computes a build's digest.
- In workflow mode, `status` finds the run whose deployment Pages serves, checks that it is a trusted run of the named workflow on the default branch, and answers the digest that run recorded for the site. It never fetches the live site.
- In workflow mode, `publish` uploads and dispatches nothing. It waits, for a bounded time, until the copy Pages serves has the planned digest, and fails early when the workflow deployed something else.
- The adapter refuses a repository whose Pages `build_type` is not `workflow`, and one whose `github-pages` environment lets a branch other than the default branch deploy.

No change to the adapter protocol or the core: the adapter answers digests, as every adapter does.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `pages-adapter`: adds workflow mode: its configuration, the `digests` command, `status` from the served run, `publish` as a wait, and its refusals.

## Impact

- `crates/sitesync-pages`: a module for the Pages, deployment and workflow run calls through `gh api` and `gh run download`; `config.rs` reads the mode, workflow and wait settings; `main.rs` gains the `digests` command.
- `docs/adapters.md`: the workflow mode, the workflow steps it needs, and its trust claim.
- No new crate. The adapter still runs only `git` and `gh`.
