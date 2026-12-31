## ADDED Requirements

### Requirement: Every demo's copies fit their hosts

`site:build` SHALL write each demo's Claude and ChatGPT copies so that `sitesync check --adapters`, with the Pages, Claude and ChatGPT adapters, reports no problem. A Pages copy SHALL keep a page's home link `../` as committed. A Claude or ChatGPT copy SHALL replace it with the Pages home of the repository named by the page's `sitesync-forms` tag, and a page that links to `../` without that tag SHALL fail the build.

#### Scenario: A demo's Claude copy links home to Pages

- **WHEN** `site:build --site site/coach --copy claude --forms https://github.com/example-person/sitesync/issues/new` runs
- **THEN** `index.html` links to `https://example-person.github.io/sitesync/` and holds no `href="../"`

#### Scenario: A demo's Pages copy keeps its relative home link

- **WHEN** `site:build --site site/coach` runs
- **THEN** `index.html` still links to `../`

### Requirement: The Pages home comes from the forms repository

For `https://github.com/OWNER/REPO/issues/new`, the Pages home SHALL be `https://OWNER.github.io/REPO/`, or `https://OWNER.github.io/` when REPO is `OWNER.github.io`, with OWNER in lowercase.

#### Scenario: A project site

- **WHEN** the forms tag names `example-person/sitesync`
- **THEN** the home link is `https://example-person.github.io/sitesync/`

#### Scenario: A user site's home is the root

- **WHEN** a Claude copy is built with `--forms https://github.com/Example-Person/example-person.github.io/issues/new`
- **THEN** its home link is `https://example-person.github.io/`

### Requirement: A Claude copy keeps text files under a served type

A Claude copy's build SHALL keep each `data/<collection>.jsonl` and each `ai/<feature>.md` under its own name plus `.txt`, with the same bytes, and SHALL tag every page `<meta name="sitesync-text-suffix" content=".txt">`. No other copy SHALL be renamed or tagged. The browser module SHALL add `.txt` to the rows and instructions files it fetches only when that tag holds exactly `.txt`, and SHALL ignore any other value.

#### Scenario: Rows and instructions on a Claude copy

- **WHEN** a page tagged with the `.txt` suffix opens its site and calls an `ai` feature
- **THEN** it reads `data/tips.jsonl.txt` and `ai/coach.md.txt`, and asks for no `.jsonl` or `.md` file

#### Scenario: A hostile suffix

- **WHEN** a page's `sitesync-text-suffix` tag holds `/../../secret`
- **THEN** the module fetches `data/tips.jsonl` and nothing naming `secret`

### Requirement: CI checks every demo's copies against their adapters

`mise run ci` SHALL build every demo's copies with `site:build` and run `sitesync check --adapters` on them with the local adapter programs, which answer only `describe`, using a made-up ChatGPT project id, no account and no host, and SHALL fail when any copy has a problem. It SHALL change no file under `site/`.

#### Scenario: A demo that climbs out of its artifact

- **WHEN** a demo's Claude copy links to `../`
- **THEN** `mise run site:fit` fails and names the demo
