# build-stamp Specification

## Purpose

Let a reader and a maintainer see which commit, version and changes a hosted build holds, derived from git alone, without making a merge that leaves the site's files alone publish anything.

## Requirements

### Requirement: A build stamp names the commit that last changed the build's inputs

`sitesync stamp SITE --out BUILD` SHALL write `BUILD/sitesync-build.json` whose `source_commit` is the last commit, from `HEAD`, that changed the build's inputs: the site folder by default, or each `--input` path when given. Changes under `SITE/records/`, `SITE/dist/` and `SITE/.sitesync/` SHALL never count. The file SHALL hold no digest of the build.

#### Scenario: An unrelated merge

- **WHEN** a site is stamped and published, a commit that changes only files outside its inputs lands, and the site is built and stamped again
- **THEN** the build's digest is unchanged and `plan --detailed-exitcode` exits 0, publishing nothing

#### Scenario: A record commit

- **WHEN** the only commit after the site's last change adds `SITE/records/pages.json`
- **THEN** `source_commit` is still the site's last change

#### Scenario: A change to the site

- **WHEN** a commit changes a file in the site folder
- **THEN** `source_commit` is that commit and the build's digest differs

### Requirement: Version, time and label come from the source commit

The stamp SHALL hold `v`, `site`, `source_date_epoch` as the source commit's committer time, `version` as `git describe --tags --always` of the source commit, and `label`, which defaults to the version and the commit's date in UTC and can be set with `--label`.

#### Scenario: Defaults

- **WHEN** the source commit carries the tag `v1.2.0` and was committed on 2026-03-04 UTC
- **THEN** `version` is `v1.2.0` and `label` is `v1.2.0 (2026-03-04)`

### Requirement: The stamp links the pull request and issue when known

When `--repository https://github.com/OWNER/REPO` is given, the stamp SHALL add `pull_request` when the source commit's title ends with `(#N)`, and `issue` when the last line of its message before any Git trailers, such as `Co-authored-by:`, and the `---------` rule of a squash merge starts with `#N `, each as a link under that repository. Without `--repository`, it SHALL add neither.

#### Scenario: A squash-merged pull request

- **WHEN** the source commit's title is `✨ feat(chat): add replies (#12)` and its last line before the trailers is `#7 Let readers reply`
- **THEN** the stamp holds `pull_request` `https://github.com/OWNER/REPO/pull/12` and `issue` `https://github.com/OWNER/REPO/issues/7`

### Requirement: A changelog lists the Conventional Commit titles that changed the inputs

The command SHALL write `BUILD/sitesync-changelog.json` with the commits that changed the build's inputs, up to and including the source commit, newest first and at most 100, each with its commit, time, type, scope, whether it is breaking, title and pull request number. A title that is not a Conventional Commit, with or without a leading emoji, SHALL be left out, as SHALL merge commits and titles holding control characters.

#### Scenario: Mixed titles

- **WHEN** the inputs were changed by `🐛 fix(chat): keep drafts`, by `update stuff` and by a merge commit
- **THEN** the changelog lists the `fix` entry alone

### Requirement: The stamp refuses values that could carry markup

The command SHALL write nothing and exit 2 when a label, given or derived, holds a character outside letters, digits, space and `._:+()/-` or is longer than 80 characters, when a tag name `git describe` returns holds a character outside letters, digits and `._+-`, or when `--repository` is not a GitHub repository address.

#### Scenario: A tag that carries markup

- **WHEN** the source commit carries the tag `v1"><script>`
- **THEN** the command exits 2 and writes nothing

### Requirement: The stamp refuses to name the wrong commit

The command SHALL write nothing and exit 2 when the repository is shallow, the inputs have uncommitted changes, no commit changed the inputs, an input path lies outside the checkout or holds `..`, the commit time is before 1970 or after 9999, `BUILD` is not a folder or is a symbolic link, or `BUILD` already holds `sitesync-build.json` or `sitesync-changelog.json`.

#### Scenario: A planted stamp

- **WHEN** the site's files include a `sitesync-build.json` that the build copied into `BUILD`
- **THEN** the command exits 2 and leaves that file as it was

#### Scenario: A shallow clone

- **WHEN** the checkout was cloned with `--depth 1`
- **THEN** the command exits 2, because it cannot find the commit that last changed the inputs

### Requirement: A page shows the build's label and commit without a fetch

A build stamped by `site:build` SHALL carry `<meta name="sitesync-label">` and `<meta name="sitesync-commit">` in each page. `site/shared/sitesync.js` SHALL expose them as the site's `build`, accepting a commit only as 40 or 64 lowercase hexadecimal characters and a label only up to 80 characters, and SHALL show the label and the commit's first 12 characters, as text, at the foot of the page. It SHALL fetch nothing to do so, and SHALL show no notice that a newer version exists.

#### Scenario: A stamped page

- **WHEN** a page with both tags opens its site
- **THEN** the page's foot shows `Version <label> · commit <first 12 characters>`

#### Scenario: An unstamped page

- **WHEN** a page has neither tag
- **THEN** the site's `build` is null and the page shows no build line
