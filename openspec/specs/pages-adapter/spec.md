# pages-adapter Specification

## Purpose

The GitHub Pages adapter publishes a site's build to a Pages branch that several sites share, reports which build the branch holds, and turns issues sent through the site's issue forms into rows.

## Requirements

### Requirement: Configuration only from the environment

The adapter SHALL read its repository, branch, work folder, root site and address only from its environment, SHALL refuse a value outside a narrow pattern, and SHALL run `git` and `gh` with argument lists and no shell.

#### Scenario: A repository name shaped like an option

- **WHEN** `SITESYNC_PAGES_REPO` is `--upload-pack=x/y`
- **THEN** the adapter answers `ok:false` and runs no program

#### Scenario: No work folder

- **WHEN** `SITESYNC_PAGES_WORK` is missing or relative
- **THEN** every request but `describe` answers `ok:false`

### Requirement: Each site has its own folder

The adapter SHALL publish site `S` to folder `S/` on the branch, or to the branch's top level when `S` is the configured root site, and SHALL leave every other site's folder unchanged.

#### Scenario: Publishing one site keeps another

- **WHEN** `chat` is published to a branch that holds `game/` with its marker
- **THEN** the new commit holds `game/` byte for byte as before

#### Scenario: Publishing the root keeps the sites

- **WHEN** the root site's last publish wrote `old.html`, the branch also holds `chat/`, and a build without `old.html` is published as the root
- **THEN** the new commit holds `chat/` unchanged and no `old.html`

#### Scenario: A site folder without its marker

- **WHEN** someone deleted `chat/.sitesync-digest` from the branch and the root site is published
- **THEN** the new commit still holds `chat/`, since the root's own list of names does not include it

### Requirement: Status reports what the branch holds

`status` SHALL answer the digest of the site's files on the branch tip, computed as the core computes a build digest, `live: null` when the branch or the site's marker is missing, and `ok:false` when the repository cannot be reached or the marker is not a digest.

#### Scenario: A branch that does not exist yet

- **WHEN** the repository has no `gh-pages` branch
- **THEN** `status` answers `{"ok":true,"live":null}`

#### Scenario: A marker with a bad digest

- **WHEN** `chat/.sitesync-digest` on the branch holds `sha256:zz`
- **THEN** `status` answers `ok:false` and names the marker

#### Scenario: A file changed by hand on the branch

- **WHEN** someone commits a change to `chat/index.html` on the branch
- **THEN** `status` answers a digest that differs from the marker's, so `plan` lists a publish

### Requirement: Publish is conditional and never forced

`publish` SHALL refuse when the site's digest on the branch differs from the request's `from`, SHALL push without force, and on a rejected push SHALL fetch and try once more on the new tip, checking `from` again.

#### Scenario: Someone published after the plan

- **WHEN** the branch shows a digest other than `from`
- **THEN** `publish` answers `ok:false` and pushes nothing

#### Scenario: A folder sitesync did not make

- **WHEN** the branch holds `chat/` without a marker and `from` is null
- **THEN** `publish` answers `ok:false` and pushes nothing

#### Scenario: The staging folder changes during a publish

- **WHEN** a staged file's bytes differ from the bytes the request's digest covers
- **THEN** `publish` answers `ok:false` and pushes nothing

#### Scenario: Publish then status

- **WHEN** a build is published
- **THEN** a following `status` answers the build's digest

### Requirement: Rows from issue forms

`pull` SHALL read every issue, open or closed, that carries the labels `sitesync row`, `site:<site>` and `collection:<collection>`, and SHALL map its body to fields with the one issue form template on the default branch that applies those labels.

#### Scenario: A comment sent through the form

- **WHEN** an issue made with the `doc-comment` form says `### block\n\nb5\n\n### text\n\nNice.`
- **THEN** `pull` returns a row with id the issue number, `at` its creation time, the author's numeric id and login, and fields `block: b5` and `text: Nice.`

#### Scenario: Every page

- **WHEN** 250 issues match
- **THEN** `pull` returns them over pages with a cursor and says `complete: true` only on the last

### Requirement: A body the form could not have written is skipped

`pull` SHALL skip an issue whose body has a heading that is not the template's next label, a value outside a dropdown's options, or a multi-line value for a one-line input, and SHALL still return the other rows.

#### Scenario: Extra headings

- **WHEN** an issue body adds `### author` between the template's headings
- **THEN** that issue gives no row and the other issues still do

#### Scenario: A label not in the template

- **WHEN** an issue body's headings are `### block` and `### owner`
- **THEN** that issue gives no row

### Requirement: Only a small template subset

The adapter SHALL read an issue form template only when every line belongs to the subset the repository's templates use, and SHALL answer `ok:false` for a template with an anchor, alias, tag, flow mapping, tab, or an unknown key.

#### Scenario: A template outside the subset

- **WHEN** the matching template uses a YAML anchor `&x`
- **THEN** `pull` answers `ok:false` and names the template line
