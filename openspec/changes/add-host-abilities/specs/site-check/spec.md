# Spec Delta

## ADDED Requirements

### Requirement: Every feature states what a reader gets on every copy

The manifest MAY hold `features`, each naming one ability in `needs`, one of `ai`, `presence`, `speech`, `dictation`, `upload` or `connectors`. The parser SHALL refuse a feature whose `on` says nothing about one of the site's copies, names a copy the site does not have, or gives a `link` or `none` without a reason.

#### Scenario: A copy is missing from a feature

- **WHEN** a feature's `on` names `claude` and `pages` and the site's copies are `claude`, `chatgpt` and `pages`
- **THEN** `check` exits non-zero and names the feature and the copy `chatgpt`

#### Scenario: An unknown ability

- **WHEN** a feature has `"needs": "telepathy"`
- **THEN** `check` exits non-zero and lists the abilities it knows

#### Scenario: A none without a reason

- **WHEN** a feature's entry for `pages` is `{"none": true}`
- **THEN** `check` exits non-zero

### Requirement: A feature's entries are use, link or none

A copy's entry SHALL be the string `"use"`, `{"link": COPY, "reason": TEXT}` or `{"none": true, "reason": TEXT}`, with no other key or form. A `form` SHALL be refused in a feature.

#### Scenario: Options on an entry

- **WHEN** an `ai` feature's `claude` entry is `{"use": {"model": "large"}}`
- **THEN** `check` exits non-zero

#### Scenario: A form in a feature

- **WHEN** a feature's `pages` entry is `{"form": "ask"}`
- **THEN** `check` exits non-zero and says a form sends a row, not a feature

### Requirement: A feature's link leads to a copy that uses it

The parser SHALL refuse a feature's `link` to a copy whose entry for the same feature is not `use`, a link to the copy itself, and a feature with no `use` entry on any copy.

#### Scenario: A link to a copy that cannot use the feature

- **WHEN** the `pages` entry links to `chatgpt` and the `chatgpt` entry is `none`
- **THEN** `check` exits non-zero and names both copies

#### Scenario: A link to itself

- **WHEN** the `claude` entry is `{"link": "claude", "reason": "…"}`
- **THEN** `check` exits non-zero

#### Scenario: No copy uses the feature

- **WHEN** every entry of a feature is `none`
- **THEN** `check` exits non-zero and says the feature is unused

### Requirement: A connectors feature names its server and tools

A feature whose `needs` is `connectors` SHALL hold `connector`, an object with `server`, a display name of 1 to 64 letters, digits, spaces, `.`, `_` and `-` that starts and ends with a letter or digit, and `tools`, a list of 1 to 32 distinct tool names of letters, digits, `_` and `-`, kept in their case. Any other feature SHALL NOT hold `connector`.

#### Scenario: Connectors without their tools

- **WHEN** a `connectors` feature has no `connector` key
- **THEN** `check` exits non-zero and says the feature needs `server` and `tools`

#### Scenario: A tool name shaped like a path

- **WHEN** a connector's tools hold `../list`
- **THEN** `check` exits non-zero

#### Scenario: A repeated tool

- **WHEN** a connector's tools hold `list_events` twice
- **THEN** `check` exits non-zero

#### Scenario: A connector on an ai feature

- **WHEN** an `ai` feature holds `connector`
- **THEN** `check` exits non-zero

### Requirement: A copy's merged connector grant is bounded

The parser SHALL refuse a manifest in which the `connectors` features that one copy uses name more than 8 servers, or more than 32 distinct tools for one server.

#### Scenario: Two features that together ask too much

- **WHEN** two connectors features used on `claude` name the same server with 20 different tools each
- **THEN** `check` exits non-zero and names the copy and the server

### Requirement: An ai feature has its instructions in the site

For every feature whose `needs` is `ai`, `check` SHALL report a problem when the site has no file `ai/<feature>.md` of at most 16 KiB of UTF-8 text.

#### Scenario: Missing instructions

- **WHEN** the feature `coach` needs `ai` and `site/coach/ai/coach.md` does not exist
- **THEN** `check` prints a problem naming the file and exits 1

### Requirement: Feature and collection names do not overlap

The parser SHALL apply the name rule for collections to feature names, and SHALL refuse a feature whose name is also the name of a collection.

#### Scenario: A feature named like a collection

- **WHEN** a manifest has a collection `tips` and a feature `tips`
- **THEN** `check` exits non-zero

### Requirement: Check prints each feature

`check` SHALL print, for each feature, its ability and what a reader gets on each copy, with the same words for `link` and `none` that it prints for collections.

#### Scenario: A site with one feature

- **WHEN** `check site/coach` runs and the manifest has the `ai` feature `coach`
- **THEN** the output holds a line for `coach` that names `ai`, `use` on `claude` and `link to claude` on `chatgpt` and `pages`, and ends `check coach: ok`
