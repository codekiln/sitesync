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

The command SHALL write nothing and exit 2 when the repository is shallow, the inputs have uncommitted changes, no commit changed the inputs, an input path lies outside the checkout or holds `..`, the commit time is before 1970 or after 9999, `BUILD` is not a folder or is a symbolic link, or `BUILD` already holds `sitesync-build.json`, `sitesync-changelog.json` or `sitesync-changelog.html`.

#### Scenario: A planted stamp

- **WHEN** the site's files include a `sitesync-build.json` that the build copied into `BUILD`
- **THEN** the command exits 2 and leaves that file as it was

#### Scenario: A planted changelog page

- **WHEN** the site's files include a `sitesync-changelog.html` that the build copied into `BUILD`
- **THEN** the command exits 2, writes nothing and leaves that file as it was

#### Scenario: A shallow clone

- **WHEN** the checkout was cloned with `--depth 1`
- **THEN** the command exits 2, because it cannot find the commit that last changed the inputs

### Requirement: A page shows the build's label and commit without a fetch

A build stamped by `site:build` SHALL carry `<meta name="sitesync-label">` and `<meta name="sitesync-commit">` in each page. `site/shared/sitesync.js` SHALL expose them as the site's `build`, accepting a commit only as 40 or 64 lowercase hexadecimal characters and a label only up to 80 characters, and SHALL show the label and the commit's first 12 characters, as text, at the foot of the page. It SHALL fetch nothing to show the line.

#### Scenario: A stamped page

- **WHEN** a page with both tags opens its site
- **THEN** the page's foot shows `Version <label> · commit <first 12 characters>`

#### Scenario: An unstamped page

- **WHEN** a page has neither tag
- **THEN** the site's `build` is null and the page shows no build line

### Requirement: The stamp writes a changelog page a reader can open

`sitesync stamp` SHALL write `BUILD/sitesync-changelog.html` beside the two JSON files, listing the build's label, source commit and the same entries as `sitesync-changelog.json`, newest first. Every value SHALL be HTML-escaped. The page SHALL hold no script, no event handler attribute and no reference that loads anything, and SHALL carry a Content-Security-Policy that blocks every load but its own inline style. Its bytes SHALL depend only on the stamp.

#### Scenario: Same history, same page

- **WHEN** the same site at the same commit is stamped into two empty folders
- **THEN** the two `sitesync-changelog.html` files are byte for byte the same

#### Scenario: A title that carries markup

- **WHEN** a commit that changed the site has the title `fix(chat): <script>alert(1)</script> & "quotes"`
- **THEN** the page shows that text escaped, as `&lt;script&gt;`, `&amp;` and `&quot;`, and holds no `<script` element

### Requirement: The changelog page links only to the repository's own commits and pull requests

When `--repository` is given, each entry's commit SHALL link to `REPOSITORY/commit/<commit>` and its pull request number to `REPOSITORY/pull/<number>`. Without `--repository`, the page SHALL hold no link but one back to the site, `./`.

#### Scenario: With a repository

- **WHEN** the site is stamped with `--repository https://github.com/example-person/sitesync` and an entry names pull request 12
- **THEN** the page links `https://github.com/example-person/sitesync/pull/12` and that entry's commit, and no other address outside the build

#### Scenario: Without a repository

- **WHEN** the site is stamped without `--repository`
- **THEN** the page's only link is `./`

### Requirement: Each stamped page names its changelog page

`site:build --stamp` SHALL give each page it stamps `<meta name="sitesync-changelog">` holding the relative path from that page to the build's `sitesync-changelog.html`, so the path resolves for a page in a nested folder.

#### Scenario: A nested page

- **WHEN** a stamped build holds `index.html` and `nested/page.html`
- **THEN** their tags hold `sitesync-changelog.html` and `../sitesync-changelog.html`, and each resolves to the build's changelog page

### Requirement: CI checks that every stamped copy shows its version

`mise run ci` SHALL stamp every demo's Pages, Claude and ChatGPT copies and the home page with `site:build --stamp`, in a repository of its own with made-up ids, and SHALL fail when a page lacks its label, commit or changelog tag, or when the changelog tag does not resolve to a file in the build.

#### Scenario: A missing changelog page

- **WHEN** a stamped copy's page names a changelog page the build does not hold
- **THEN** `site:build-test` fails

### Requirement: The build line links to the changelog page

`site/shared/sitesync.js` SHALL follow the build line with a "Changes" link whose address is the page's `sitesync-changelog` tag, only when that tag is `sitesync-changelog.html` preceded by up to 16 `../`. Any other value SHALL leave the line without a link. Showing the link SHALL fetch nothing.

#### Scenario: A stamped page

- **WHEN** a page with label, commit and changelog tags opens its site
- **THEN** the page's foot shows `Version <label> · commit <first 12 characters> · Changes`, and the link's address is the changelog tag's value

#### Scenario: A hostile changelog tag

- **WHEN** the changelog tag holds `javascript:alert(1)`, `//example.com/x.html` or `../other.html`
- **THEN** the page shows the version line with no link

### Requirement: A page that opens no site shows the build line

`site/shared/sitesync.js` SHALL export `showBuild`, which shows the same build line from the page's own tags without opening a site. A page SHALL show the line at most once, however many times it is shown or the site is opened.

#### Scenario: The piece demo

- **WHEN** a stamped page calls `showBuild` and then opens its site
- **THEN** its foot shows one build line

### Requirement: A Pages page offers a newer build when the reader returns

On a stamped page of the `pages` copy with host tag `static`, opening the site SHALL make the page fetch `sitesync-build.json`, from the folder holding the changelog page, each time it becomes visible or gains focus. When the stamp names another `source_commit` than the page's, the page SHALL show a notice naming the stamp's label, as text, with "Update now" and "Not now". "Not now" SHALL hide it until a stamp names yet another commit.

#### Scenario: Unchanged

- **WHEN** the served stamp names the page's own commit and the page gains focus
- **THEN** the page shows no notice

#### Scenario: Newer

- **WHEN** a newer build is served and the page gains focus
- **THEN** the page shows `A new version of this page is available: <label>.` and does not reload

### Requirement: The stamp check is quiet and rare

The stamp fetch SHALL be same-origin, skip the browser cache and refuse a redirect. Checks SHALL never overlap and SHALL be at least 60 seconds apart, whatever their outcome.

#### Scenario: Many focus events

- **WHEN** the page gains focus and becomes visible 20 times within a minute
- **THEN** the page fetches the stamp once

### Requirement: The notice ignores a stamp it cannot use

The page SHALL show no notice and no message, and SHALL not retry before the next check, when the stamp cannot be fetched, answers other than 200, is longer than 16,384 characters, is not JSON, or lacks `v` 1, a `source_commit` of 40 or 64 lowercase hexadecimal characters, or a `label` of 1 to 80 letters, digits, spaces and `._:+()/-`, or names another site.

#### Scenario: A label that carries markup

- **WHEN** the served stamp's label is `<img src=x onerror=alert(1)>`
- **THEN** the page shows no notice

#### Scenario: A missing stamp

- **WHEN** the stamp answers 404 or the network fails
- **THEN** the page shows no notice and no error

### Requirement: The page reloads only when the reader asks, after saving

The page SHALL never reload by itself. "Update now" SHALL run each save function the page registered, in order, and reload only after every one succeeds. When a save fails, the page SHALL stay, keep what the reader typed, and say that the unsaved text could not be kept.

#### Scenario: A draft survives the update

- **WHEN** the reader types a message, sees the notice and chooses "Update now"
- **THEN** the page reloads onto the newer build and the message is back in its field

#### Scenario: A refused save

- **WHEN** the browser refuses to store the draft and the reader chooses "Update now"
- **THEN** the page does not reload, the draft stays in its field, and the notice says the text could not be kept

### Requirement: The agent-host copies stay inactive

A page on the Claude artifact or ChatGPT Site copy, or with a host tag other than `static`, or without its stamp tags, SHALL fetch no stamp and add no focus or visibility listener, until a live check shows a page on that host can fetch a file from its own build.

#### Scenario: A Claude copy

- **WHEN** a stamped page on the Claude copy gains focus
- **THEN** it fetches nothing and shows no notice
