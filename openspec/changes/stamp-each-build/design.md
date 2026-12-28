# Design

## Context

See proposal.md for the reasons. These facts shape the design:

- `plan` publishes a copy when the digest of `dist/<copy>/` differs from what its host shows. Anything in the build that changes with every merge would publish every site on every merge.
- `site:build` copies each site folder (less `records/`, `dist/`, `.sitesync/`, `worker/`), `site/shared/` and, for the home page, the garden example into `dist/<copy>/`, and sets meta tags with `sed`. It never changes a tracked file.
- The Pages workflow checks out with `actions/checkout`, which fetches one commit by default, builds sitesync in release mode before `site:build`, then plans and applies.
- The core runs `git` with an argument list and a cleared environment (`git.rs`) and never reads the clock. A commit's own time is history, not the clock.
- Whether a page on a Claude artifact or a ChatGPT Site can fetch a file from its own build is untested (#203).

## Goals / Non-Goals

**Goals:** a stamp that depends only on the commit that last changed the build's inputs; one implementation every site's build can call; a page that shows its label and commit on every host.

**Non-Goals:** the "new version available" banner and any fetch of the stamp from a page; tagged site releases; a stamp for a site whose build is not made by `site:build` beyond the command itself.

## Decisions

### The core computes every field from local git; the build step calls it

`sitesync stamp` (module `stamp` in the SDK) asks `git` for the source commit (`git log -1 --format=%H%x00%ct HEAD -- <pathspecs>`), its message, `git describe --tags --always --abbrev=12 <commit>`, whether the clone is shallow, and the changelog (`git log --no-merges -n 100 <commit> -- <pathspecs>`). Each value is checked before it is written, because history is input a contributor controls. Alternative: compute the fields in shell in each build and pass them in. That repeats the same parsing in every site's build and leaves the checks to each one; the core already treats `git` output as input and runs it without a shell.

`version` describes the source commit, not `HEAD`, so an unrelated merge leaves it alone. A new tag on the source commit itself, or a nearer tag on its ancestors, changes it; that is a release and publishing it is correct.

### Inputs are pathspecs relative to the top of the checkout

By default the input is the site folder. `--input PATH`, repeated, replaces it, for a build that reads files elsewhere (`site/shared/`, the build script) or only part of a folder (the home page). Each path is resolved against the working folder and must lie inside the checkout with no `..` component. Each becomes a `:(top,literal)` pathspec, and `SITE/records`, `SITE/dist` and `SITE/.sitesync` become `:(top,literal,exclude)` pathspecs, so a record commit never moves `source_commit`. `site:build` passes the site folder, `site/shared` and `.mise/tasks/site/build` for a demo, and the home page's own files for the home page.

### Refusals instead of a quiet wrong stamp

A shallow clone would name the wrong commit and change the stamp on every merge, so it is refused and the Pages workflow fetches full history. Uncommitted changes to the inputs would stamp a commit the build does not match. A build folder that already holds a stamp means the site's own files carry one, which could claim any commit; the stamp is written with `create_new`. Label and tag characters are limited so the build script's `sed` and a page's meta tag cannot be broken out of; `sitesync.js` still inserts them as text.

### Label and changelog

`label` defaults to `<version> (<YYYY-MM-DD>)`, the date computed from `source_date_epoch` in UTC with integer arithmetic. `--label` overrides it. A changelog entry is parsed from a title of the form `[emoji ]type(scope)!: description`; type is lowercase letters, scope is letters, digits and `_./-`, and a trailing `(#N)`, after a space, becomes `pull_request`. The changelog is its own file so a later banner can fetch the small stamp alone.

### Pages show the stamp from meta tags

`site:build --stamp PROGRAM` runs `PROGRAM stamp` on each build, then copies `label` and `source_commit` into `sitesync-label` and `sitesync-commit` tags placed after the `sitesync-host` tag. `sitesync.js` reads the tags when a site opens and appends `<p class="sitesync-build">` to the page body. Reading tags works on every host; fetching `sitesync-build.json` waits for the live check. `--repository` is taken from `--forms` when given, since both name the same GitHub repository. Without `--stamp`, the build is as before, so `site:build-test` and a person's build need no sitesync binary.

## Risks / Trade-offs

- [A change to the build script republishes every site] → It counts as an input on purpose: the build it makes may differ.
- [The first stamped run publishes every copy once] → Expected; the build gains two files.
- [Full history makes the Pages checkout slower] → The repository is small; `fetch-depth: 0` is the documented way to get it.
- [A history rewrite changes `source_commit`] → The default branch is not rewritten; a rewrite would be published as a new build.

## Migration Plan

No data migrates. The Pages workflow adds `fetch-depth: 0` and `--stamp`; its next run publishes each copy once with the stamp. Rollback is a revert.
