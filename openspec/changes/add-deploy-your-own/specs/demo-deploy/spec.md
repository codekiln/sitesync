# Spec Delta

## MODIFIED Requirements

### Requirement: The deploy publishes through apply

The Pages workflow SHALL build every site, run `sitesync plan` and `sitesync apply` for each, and commit only the changed `records/` files back to the default branch, with an adapters file outside the checkout. It SHALL run only in the upstream repository, or in a repository whose variable `SITESYNC_PAGES_CI` is `true`. It SHALL build the pages with the running repository's own issue form address.

#### Scenario: A merge to main

- **WHEN** a commit that changes `site/chat` lands on `main`
- **THEN** the workflow publishes the chat copy and commits `site/chat/records/pages.json`

#### Scenario: The next run

- **WHEN** the workflow runs again with no new commit
- **THEN** every `plan` prints nothing and the workflow commits nothing

#### Scenario: A fork that has not opted in

- **WHEN** a commit lands on `main` in a fork without `SITESYNC_PAGES_CI`
- **THEN** the workflow's job is skipped, and nothing is published or committed

#### Scenario: A fork that has opted in

- **WHEN** a fork `sam/sitesync` with `SITESYNC_PAGES_CI` set to `true` publishes
- **THEN** each page's `sitesync-forms` tag is `https://github.com/sam/sitesync/issues/new`

## ADDED Requirements

### Requirement: Builds for each copy without hand edits

The demos' build SHALL write `dist/<copy>/` for a copy given as a build input, with that copy's name in the page's `sitesync-copy` tag and the issue form address given as a build input in its `sitesync-forms` tag, and SHALL change no file under version control.

#### Scenario: A fork's Claude build

- **WHEN** the build runs with copy `claude` and the forms address `https://github.com/sam/sitesync/issues/new`
- **THEN** `site/chat/dist/claude/index.html` holds both values, and `git status` shows no change

### Requirement: Setting up adapters

`adapters:init` SHALL add entries keyed to this checkout to the person's adapters file for each host they choose, SHALL never change or remove an entry that already exists, SHALL write the file outside the repository with permissions the core accepts, and SHALL give each agent adapter's entry exactly that adapter's documented tool lists.

#### Scenario: An existing entry

- **WHEN** the adapters file already has a `pages` entry and the person chooses `pages` and `claude`
- **THEN** the `pages` entry is unchanged, a `claude` entry is added for each demo, and the command lists the entry it skipped

#### Scenario: A fork the account cannot push to

- **WHEN** the signed-in `gh` account cannot push to the repository the checkout's `origin` names, or the repository's Issues are off
- **THEN** `adapters:init` adds no `pages` entry and says which account, repository and check failed

### Requirement: A person's deploy keeps its state outside the fork

`demo:deploy` SHALL plan and apply each demo's copies that have an adapter entry for this checkout, SHALL keep records, plans, work orders, saved results and builds that hold a private id in a state folder outside the repository, SHALL add each private id it sees to the live-id list before any record or state names it, and SHALL say for each copy whether it was published, already current, or skipped and why. It SHALL ask the person in a terminal before its first host write.

#### Scenario: A first deploy

- **WHEN** a person with `pages` and `claude` adapters runs `mise run demo:deploy`, answers `yes`, and the agent completes each agent step
- **THEN** each demo is published to both copies, the records are under the state folder, the live-id list holds each artifact's slug and address, and `git status` in the fork shows no change and no ignored file under `site/` holds a slug

#### Scenario: A second deploy

- **WHEN** `demo:deploy` runs again with no change
- **THEN** every copy is reported already current and no host is written

#### Scenario: An adapter entry for another repository

- **WHEN** the adapters file's entry for this checkout's `pages` copy names a repository other than the one `origin` names
- **THEN** `demo:deploy` writes nothing, names the entry, and exits 2
