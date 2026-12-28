# data-sync Specification

## Purpose

Let a schedule bring readers' rows into a data repository with no person present, as a branch and a pull request a person reviews, with the same result whenever it runs.

## Requirements

### Requirement: Pull can say whether it changed anything

`pull --detailed-exitcode` SHALL exit 0 when it changed no rows file and 3 when it changed at least one, in both cases only when every collection's read was complete and no row was skipped for its schema. Otherwise it SHALL exit 1, whether or not it wrote rows, and SHALL keep exit 2 and exit 4 as they are.

#### Scenario: Nothing new on the host

- **WHEN** `pull --from pages --detailed-exitcode` finds no new row
- **THEN** it exits 0 and no file in the data root changes

#### Scenario: New rows

- **WHEN** the same command finds two new rows
- **THEN** it writes them and exits 3

#### Scenario: A read cut short by the host

- **WHEN** a collection's read ends with `complete: false`, such as a table past the host's row limit
- **THEN** the command exits 1 and says the pull is not a full copy

#### Scenario: A row skipped for its schema

- **WHEN** the pull writes two rows and skips one written under another schema
- **THEN** the command writes the two rows and exits 1

#### Scenario: A copy that needs an agent

- **WHEN** the copy's adapter needs an agent
- **THEN** the command exits 4 with a work order, as without the flag

### Requirement: A pull's result does not depend on when it runs

`pull` SHALL write the same rows files for the same host rows and the same data commit, whatever the time, and SHALL write no time of its own into any file.

#### Scenario: The same pull on two days

- **WHEN** the same host rows are pulled from the same data commit on two days
- **THEN** the rows files are the same

### Requirement: The example workflow syncs a data repository on a schedule

`docs/examples/data-sync.yml` SHALL be a GitHub Actions workflow that runs on a fixed schedule, pulls on a branch with a fixed name, commits with a message that holds no time, pushes without force, and opens or updates one pull request. It SHALL leave no branch and no pull request when `pull` exits 0, SHALL push the rows and then end as failed when `pull` exits 1, and SHALL fail without pushing on any other status than 0, 1 or 3.

#### Scenario: Nothing new

- **WHEN** the workflow runs and `pull` exits 0
- **THEN** it pushes nothing and opens no pull request

#### Scenario: A pull that is not a full copy

- **WHEN** the workflow runs and `pull` exits 1 after writing rows
- **THEN** the branch gains the rows and the run ends as failed

#### Scenario: New rows while a pull request is open

- **WHEN** the workflow runs, `pull` exits 3, and the sync branch already has an open pull request
- **THEN** the branch gains one commit and the same pull request shows it

### Requirement: The example workflow is pinned and narrow

The example workflow SHALL name every action by a commit, SHALL ask for no permission beyond writing contents and pull requests, SHALL run one sync at a time, SHALL take credentials only from the repository's secrets, SHALL keep its state folder outside the checkout, and SHALL upload no artifact. A check in `mise run ci` SHALL fail when the file breaks one of these.

#### Scenario: An action named by a tag

- **WHEN** the example workflow names an action as `@v4`
- **THEN** `mise run ci` fails and names the line

#### Scenario: An added permission

- **WHEN** the example workflow asks for `actions: write`
- **THEN** `mise run ci` fails

#### Scenario: An artifact upload

- **WHEN** the example workflow gains a step that uploads the state folder
- **THEN** `mise run ci` fails
