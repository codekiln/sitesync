# Spec Delta

## Purpose

The live harness checks sitesync's whole loop, publish, rows written on a host, pull and a second plan, against a person's own accounts, using throwaway copies it creates and removes, and keeps every real id out of the repository and out of its report.

## ADDED Requirements

### Requirement: Everything a run makes stays outside the repository

A live run SHALL keep its test site's repository, adapters file, state, work orders and saved results in a run folder under the person's state folder, and its report in the state folder's `reports/`, SHALL refuse a run folder inside a git working tree, behind a symbolic link, or writable by another user, and SHALL change nothing in the checkout it was started from.

#### Scenario: A run from a fork

- **WHEN** `mise run live:test` completes in a fork's checkout
- **THEN** `git status` in the checkout shows no change and no file in the checkout holds an id the run created

### Requirement: Throwaway copies only

A live run SHALL publish only to copies it names for the run: a Pages branch `sitesync-live-<run>`, a new Claude artifact titled `sitesync live test <run>`, and the person's ChatGPT test Site from `live.json`. Each name SHALL hold the run id. It SHALL refuse to start when any of these equals a copy in the person's own adapter entries, and SHALL refuse a ChatGPT test Site that `list_sites` does not show as the person's own, with the configured title, private to its owner.

#### Scenario: The test Site is a real copy

- **WHEN** `live.json`'s ChatGPT project id equals the project id of an entry in the adapters file
- **THEN** `live:test` writes nothing to any host, names the entry, and exits 2

#### Scenario: A configured Claude slug

- **WHEN** the person's `claude` entry sets `SITESYNC_CLAUDE_SLUG`
- **THEN** the run's adapters file leaves it out, and the run's first publish creates a new artifact

### Requirement: Rows are written without a protocol request

The harness SHALL write each test row with the host's own means in the layout the adapter reads: a Pages row as an issue whose body is rendered from the fork's form template by the Pages adapter's template reader; a Claude row as the owner's document under `readers/`; a ChatGPT row in the Site's `rows` table, inserted by a D1 migration in the run's build of the test site, because no Sites plugin tool writes a row.

#### Scenario: A Pages row

- **WHEN** the harness writes the `notes` row on the `pages` copy
- **THEN** it opens one issue whose body the Pages adapter's pull reads back as that row, with the run id in its `run` field

#### Scenario: Pages and a state collection

- **WHEN** the test site's `state` collection is `none` on `pages`
- **THEN** the harness writes no row for it and the report shows it as not applicable

### Requirement: Harness orders write only to the run's copy

An agent host's writes SHALL go through a work order that names `sitesync-live`, whose tools come from a list fixed in the harness, and in which each write follows a read, in an earlier round, showing the target is the run's own copy. When a host has no tool that writes its store, the harness SHALL seed the rows through the copy's own build, and the report SHALL name that method on the row step.

#### Scenario: A harness order for another artifact

- **WHEN** the harness would write a `db_write` call whose slug is not the artifact the run created
- **THEN** it writes no order and stops the host's test with a failure

#### Scenario: A result names an artifact with another title

- **WHEN** the saved `get_artifact` result before a `db_write` shows a title other than `sitesync live test <run>`
- **THEN** the harness writes no further order and fails the host's test

#### Scenario: No tool writes a ChatGPT Site's rows

- **WHEN** the Sites plugin offers no database write tool
- **THEN** the run's `chatgpt` build holds a migration that deletes earlier `live-test` rows and inserts one made-up row per collection with the run id, the pull must return exactly those rows with origin `chatgpt`, and the report marks the row step `pass` with the method `seeded-by-migration`

### Requirement: The round trip is checked

For each tested host the harness SHALL check, in order: the publish succeeds; a second `plan` is empty; after the rows are written, `pull` brings exactly one row per written collection whose `run` field is this run's id, with the copy as its origin and the fields as written; a `state` pull is complete; and a second `pull` changes nothing. Rows from other runs SHALL be listed as leftovers and SHALL NOT fail the check.

#### Scenario: A row arrives twice

- **WHEN** the pull brings two rows with this run's id for one collection
- **THEN** the host's check fails and the report names the collection

#### Scenario: A plan that is not empty after apply

- **WHEN** the second `plan` lists a publish for the copy
- **THEN** the host's check fails at that step and the harness still tears the copy down

### Requirement: Teardown removes only what the run created

The harness SHALL record each thing it creates in the run's state before and after creating it. Teardown SHALL remove only things whose name holds the run id and that a read shows are the run's: issues and the branch on Pages, the artifact on Claude (found by title when the state has no slug), and rows on the ChatGPT test Site when a tool can remove them. A failed step SHALL stop the run and start teardown. `live:teardown --run RUN` SHALL finish a teardown later.

#### Scenario: A failure after the Claude publish

- **WHEN** the pull fails after the run created an artifact
- **THEN** the harness writes a harness order that reads the artifact, checks its owner and title, and then calls `delete_artifact` with that slug, and exits 4

#### Scenario: A create whose answer was lost

- **WHEN** `publish_files` created the artifact but the run stopped before its result was saved
- **THEN** teardown finds the artifact with `list_artifacts` by the run's title and removes it

#### Scenario: A branch someone changed

- **WHEN** the tip of `sitesync-live-<run>` is not the commit the run pushed
- **THEN** teardown leaves the branch and reports it

### Requirement: Every id goes to the live-id list

The harness and `demo:deploy` SHALL add every id of a private copy they see, such as a Claude artifact's slug and address or a ChatGPT Site's project id, address, version id and deployment id, to the live-id list before writing a record, state or report that holds it. A Pages address or an issue number in a public fork SHALL NOT be added.

#### Scenario: A new artifact

- **WHEN** a publish's saved result gives a new artifact's slug
- **THEN** the slug is in the live-id list before the run's state or a record names it

### Requirement: The report names hosts, not ids

The report SHALL give, for each tested host, each step's outcome (`pass`, `fail`, `skipped`, `not applicable`) with a fixed reason code for each failure and skip, and the number of agent rounds and host writes. It SHALL hold no id and no text a host returned; host text goes only to the run's log. The command SHALL exit 0 only when every step of every tested host passed or is not applicable.

#### Scenario: A host error that quotes a slug

- **WHEN** a failure's text holds the run's artifact slug
- **THEN** the report shows the step's reason code and no part of the text

### Requirement: The person agrees to the writes first

Before any host write or agent stop, `live:test` SHALL print the most writes the run can make per host, including each ChatGPT deployment and each delete, and SHALL wait for `yes` typed in a terminal; it SHALL refuse to start without a terminal unless given `--yes`, and `resume` SHALL never ask.

#### Scenario: The person declines

- **WHEN** the person answers anything other than `yes`
- **THEN** nothing is written to any host and the command exits 1
