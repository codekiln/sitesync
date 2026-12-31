## MODIFIED Requirements

### Requirement: A page shows the build's label and commit without a fetch

A build stamped by `site:build` SHALL carry `<meta name="sitesync-label">` and `<meta name="sitesync-commit">` in each page. `site/shared/sitesync.js` SHALL expose them as the site's `build`, accepting a commit only as 40 or 64 lowercase hexadecimal characters and a label only up to 80 characters, and SHALL show the label and the commit's first 12 characters, as text, at the foot of the page. It SHALL fetch nothing to show the line.

#### Scenario: A stamped page

- **WHEN** a page with both tags opens its site
- **THEN** the page's foot shows `Version <label> · commit <first 12 characters>`

#### Scenario: An unstamped page

- **WHEN** a page has neither tag
- **THEN** the site's `build` is null and the page shows no build line

## ADDED Requirements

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
