# demo-deploy Specification

## Purpose

The demo site is published to GitHub Pages through `sitesync plan` and `sitesync apply`, so the project's own site shows the publish path that sitesync offers its users.

## Requirements

### Requirement: Self-contained builds

Each demo and the home page SHALL have a build that writes `dist/pages/` holding every file the page loads, with no link that leaves the build folder, and leaving out `records/`, `dist/` and `.sitesync/`.

#### Scenario: Shared files are copied in

- **WHEN** the build of `site/chat` runs
- **THEN** `site/chat/dist/pages/shared/sitesync.js` exists and no file in the build refers to `../shared/`

#### Scenario: Records do not change the build

- **WHEN** a copy's record is committed and the build runs again
- **THEN** the build's digest is unchanged

### Requirement: The deploy publishes through apply

The Pages workflow SHALL build every site, run `sitesync plan` and `sitesync apply` for each, and commit only the changed `records/` files back to the default branch, with an adapters file outside the checkout.

#### Scenario: A merge to main

- **WHEN** a commit that changes `site/chat` lands on `main`
- **THEN** the workflow publishes the chat copy and commits `site/chat/records/pages.json`

#### Scenario: The next run

- **WHEN** the workflow runs again with no new commit
- **THEN** every `plan` prints nothing and the workflow commits nothing

### Requirement: Publish a linked garden note and sketch

The home page's Pages copy SHALL include a nested, generated garden note with a relative link to a second note and a sketch that loads its script and data from the same build.

#### Scenario: Rebuild after editing the note

- **WHEN** the Markdown for the note changes and the home build runs again
- **THEN** the generated note reflects the edit and the linked note and local sketch still work under the copy's path

### Requirement: A playable piece arrives whole on every copy

A demo with a playable piece SHALL have, for each copy its manifest lists, a build that holds every file the piece loads, byte for byte as committed, and that fits the limits the copy's adapter reports. `mise run ci` SHALL build each copy and check it.

#### Scenario: Each copy's build holds the piece's files

- **WHEN** CI builds the Pages, Claude and ChatGPT copies of `site/piece`
- **THEN** each build holds the piece's script modules, stylesheet, image and sounds, each identical to the committed file

#### Scenario: A build that its host cannot serve fails CI

- **WHEN** a copy's build holds a file of a type its adapter's `describe` does not list
- **THEN** the check fails and names the file and the copy

### Requirement: The piece plays from each copy's build

CI SHALL serve each copy's build the way its host serves it, open the piece in a headless browser that reaches only this machine, and play it to its end. The check SHALL fail when a file the piece asks for does not load, the image or a sound does not decode, or the page reports an error.

#### Scenario: Playing the piece on the Claude copy

- **WHEN** the Claude build is served at exact paths below a prefix, with `index.html` inside the artifact host's page skeleton, and the test plays the piece
- **THEN** the boat passes the lock, the image and both sounds decoded, and every request the page made was answered with its file

#### Scenario: A missing module fails the check

- **WHEN** a build lacks one of the piece's script modules
- **THEN** the check fails and names the file that did not load

### Requirement: The piece's binary files are made in the repository

The piece's image and sounds SHALL be written by a generator in the repository from code alone, and CI SHALL fail when a committed file differs from what the generator writes.

#### Scenario: An edited sound fails the check

- **WHEN** a committed WAV file differs from the generator's output
- **THEN** the assets check fails and names the file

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

### Requirement: The deploy stamps each build

`sitesync-live deploy`, behind `mise run demo:deploy`, SHALL build each copy with `site:build --stamp sitesync`, so every demo copy it publishes carries its version, commit and changelog. A checkout the stamp refuses, such as a shallow clone, SHALL stop the deploy with the stamp's message.

#### Scenario: A Claude copy

- **WHEN** the deploy builds a demo's Claude copy
- **THEN** it runs `mise run site:build` with `--stamp sitesync` among its arguments
