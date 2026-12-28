## ADDED Requirements

### Requirement: A run deploys a site whose rows live in a data repository

When given a data root, the reconciler SHALL fetch the data repository's default branch, move the data checkout to its head as the remote holds it, stop with exit 2 and publish nothing when the data checkout has uncommitted changes, write the export before the build, and give `plan` and `apply` the data root and the state folder. A commit that lands only in the data repository and changes a published collection SHALL be published as a code merge is.

#### Scenario: First publish of a site with data

- **WHEN** a site's manifest names `data`, its data repository holds published rows, and the reconciler runs with the data root
- **THEN** the copy shows a build made from the export, and the run exits 0

#### Scenario: A rerun of a site with data

- **WHEN** the reconciler runs again with no commit in either repository between the runs
- **THEN** it publishes nothing, pushes nothing to either repository and calls `gh` no time

#### Scenario: A row merged into the data repository

- **WHEN** a commit adding a published row lands on the data repository's default branch and no code commit lands
- **THEN** the run publishes the new build and pushes a record commit to the data repository

#### Scenario: A data checkout with changes

- **WHEN** a tracked file in the data checkout has a change
- **THEN** the run exits 2 and publishes nothing

### Requirement: A site with data keeps its records in the data repository

For a site with data, the reconciler SHALL keep each copy's record at `records/<copy>.json` in the data root, and before `plan` SHALL put that record, or the absence of one, into the state folder. After `apply`, it SHALL commit only that file in the data checkout with the message `🍱 chore(site): record the <copy> copy of <site>`, push it to the data repository's default branch without force, and push nothing for the record to the code repository.

#### Scenario: The record commit of a site with data

- **WHEN** a run publishes the `pages` copy of `reading-list`, a site with data
- **THEN** the data repository's newest commit changes only `<data root>/records/pages.json`, its message is `🍱 chore(site): record the pages copy of reading-list`, and the code repository's default branch does not move

#### Scenario: A fresh state folder

- **WHEN** the record is on the data repository's default branch, the host shows its build, and a run starts with an empty state folder
- **THEN** the run publishes nothing and pushes nothing

### Requirement: A refused push to the data repository stops the run

When the push of a record to the data repository is refused, the reconciler SHALL post `error`, release its claim and exit 2.

#### Scenario: A newer data commit landed during the run

- **WHEN** a commit lands on the data repository's default branch after the run fetched it and before the record is pushed
- **THEN** the push is refused without force, the deployment gets `error`, the claim is released, the run exits 2, and the next run publishes the newer rows

### Requirement: A claim of a site with data names both commits

For a site with data, a claim SHALL also name the data commit, and a claim in progress SHALL hold off a run only when it names the same code commit and the same data commit.

#### Scenario: Two runs of a site with data start together

- **WHEN** two runs fetch the same claim and both plan a publish of the same pair of commits
- **THEN** one run publishes; the other's claim push is refused and it publishes nothing

### Requirement: A copy of a site with data that needs an agent waits for one

When `plan` or `apply` exits 4 for a copy of a site with data, the reconciler SHALL behave as it does for a site without data: the deployment stays `queued` with "needs an agent session", and nothing is pushed to either repository for that copy.

#### Scenario: A Claude copy of a site with data

- **WHEN** the `claude` copy's adapter answers `status` with tool calls
- **THEN** the run exits 4, the deployment is `queued` with "needs an agent session", and neither repository's default branch moves
