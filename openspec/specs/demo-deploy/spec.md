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
