# site-check Specification

## Purpose

`sitesync check` tells a site's owner, a pre-commit hook or CI whether a site's manifest and rows keep the model's rules, without a network or an adapter.

## Requirements

### Requirement: Every collection states what a reader can do on every copy

The manifest parser SHALL refuse a collection that says nothing about one of the site's copies, and SHALL refuse a `link` or `none` without a reason.

#### Scenario: A copy is missing

- **WHEN** a collection's `on` object names two of three copies
- **THEN** `check` exits non-zero and names the collection and the missing copy

#### Scenario: A link has no reason

- **WHEN** an access entry is `{"link": "claude"}` with no `reason`
- **THEN** `check` exits non-zero

### Requirement: Links lead to a copy where readers can write

The parser SHALL refuse a `link` to a copy whose access for the same collection is not `write`, and a `form` on a `state` collection.

#### Scenario: Link to a copy that cannot write

- **WHEN** the Pages copy links to a copy whose access is `none`
- **THEN** `check` exits non-zero

### Requirement: Rows keep their collection's rules

`check` SHALL report a row that holds an undeclared key, breaks a field's type, length or pattern, comes from a host that is not a copy or `git`, or appears twice, and a rows file that is not sorted and canonical.

#### Scenario: A hand-edited row breaks the manifest

- **WHEN** a row in `data/` holds a field the manifest does not declare
- **THEN** `check` prints a problem naming the row and exits 1

#### Scenario: A row written in git

- **WHEN** a row's host is `git` and its fields keep the rules
- **THEN** `check` accepts it

### Requirement: Collections kept on their host have no file

`check` SHALL report a rows file for a collection whose `reach` is `host`.

#### Scenario: A host-only collection has a file

- **WHEN** `data/presence.jsonl` exists and `presence` has `reach: host`
- **THEN** `check` reports it

### Requirement: Every secret states its answer on every copy

The manifest MAY hold `secrets`, an object from a secret's name to `{"purpose": TEXT, "on": {COPY: ANSWER}}`. The parser SHALL refuse a secret whose `on` says nothing about one of the site's copies or names a copy the site does not have, and a secret without a non-empty `purpose`.

#### Scenario: A copy is missing from a secret

- **WHEN** a secret's `on` names `chatgpt` and `pages` and the site's copies are `claude`, `chatgpt` and `pages`
- **THEN** `check` exits non-zero and names the secret and the copy `claude`

#### Scenario: A secret without a purpose

- **WHEN** a secret has `on` for every copy and no `purpose`
- **THEN** `check` exits non-zero and names the secret

#### Scenario: A manifest without secrets

- **WHEN** a manifest has no `secrets` key
- **THEN** `check` reads it as before

### Requirement: A secret's answers are use, not-needed or unsupported

A copy's answer SHALL be the string `"use"`, the string `"not-needed"`, or `{"unsupported": true, "reason": TEXT}` with a non-empty reason and no other key. The parser SHALL refuse any other answer, including the collection and feature forms `write`, `form`, `link` and `none`.

#### Scenario: Unsupported without a reason

- **WHEN** a secret's `pages` answer is `{"unsupported": true}`
- **THEN** `check` exits non-zero

#### Scenario: An unknown answer

- **WHEN** a secret's `claude` answer is `"maybe"` or `{"link": "chatgpt", "reason": "…"}`
- **THEN** `check` exits non-zero and lists the three answers it accepts

### Requirement: A secret is used by some copy

The parser SHALL refuse a secret whose answer is `use` on no copy.

#### Scenario: A secret every copy marks not-needed

- **WHEN** every answer of a secret is `not-needed` or `unsupported`
- **THEN** `check` exits non-zero and says the secret is unused

### Requirement: A secret's name is an environment variable name

A secret's name SHALL be 1 to 64 characters of uppercase letters, digits and `_`, starting with a letter, the form hosts use for a secret's name.

#### Scenario: A lowercase name

- **WHEN** a secret is named `openai_api_key`
- **THEN** `check` exits non-zero and states the name rule

#### Scenario: A name shaped like a path

- **WHEN** a secret is named `../KEY`
- **THEN** `check` exits non-zero

### Requirement: The manifest holds no secret value

The parser SHALL refuse, in a secret, a key such as `value`, `default` or `token` that would hold a value, and SHALL refuse a secret's name, purpose or reason that looks like a value: a word of 20 or more letters and digits that mixes both, or a PEM block header.

#### Scenario: A value beside the name

- **WHEN** a secret holds `"value": "made-up-value"`
- **THEN** `check` exits non-zero, says the manifest names secrets and never holds a value, and does not print the value

#### Scenario: A token pasted into the purpose

- **WHEN** a secret's purpose is `Key aB3dE5fG7hJ9kL1mN3pQ5rS7` with that made-up token
- **THEN** `check` exits non-zero, says the purpose looks like a secret value, and does not print the token

#### Scenario: An ordinary purpose

- **WHEN** a purpose reads `Signs Web Push messages for the 2026 reminders.`
- **THEN** `check` accepts it

### Requirement: A feature names the secrets it needs

A feature MAY hold `secrets`, a list of distinct names of declared secrets. The parser SHALL refuse a name the manifest does not declare and a name listed twice.

#### Scenario: An undeclared secret

- **WHEN** a feature lists `OPENAI_API_KEY` and `secrets` does not declare it
- **THEN** `check` exits non-zero and names the feature and the secret

### Requirement: A copy that uses a feature can hold its secrets

For each copy whose entry for a feature is `use`, the parser SHALL refuse the manifest when a secret the feature lists is `unsupported` on that copy, and SHALL say to give the feature `link` or `none` with a reason on that copy. A `not-needed` answer on such a copy SHALL be accepted, since that copy's host serves the ability without the secret.

#### Scenario: A feature used where its key cannot live

- **WHEN** the `coach` feature is `use` on `pages`, lists `OPENAI_API_KEY`, and the secret is `unsupported` on `pages`
- **THEN** `check` exits non-zero and names `coach`, `OPENAI_API_KEY` and `pages`

#### Scenario: A declared fallback

- **WHEN** the same secret is `unsupported` on `pages` and the coach's `pages` entry links to `claude`
- **THEN** `check` accepts the manifest

#### Scenario: A host that needs no key

- **WHEN** the coach is `use` on `claude` and the secret is `not-needed` on `claude`
- **THEN** `check` accepts the manifest

### Requirement: Check prints each secret

`check` SHALL print, for each secret, its name and its answer on each copy, and SHALL NOT print its purpose or reasons.

#### Scenario: A site with one secret

- **WHEN** `check` runs on a site that declares `OPENAI_API_KEY`
- **THEN** the output holds the line `OPENAI_API_KEY (secret): chatgpt use; claude not-needed; pages unsupported`, indented two spaces
