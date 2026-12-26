# Spec Delta

## MODIFIED Requirements

### Requirement: Pull refuses the default branch

Every `pull` SHALL refuse to run when the checkout that holds the rows is on its default branch: the site's checkout, or for a site with `data` the data checkout, whose default branch comes from `--data-default-branch` or its `refs/remotes/origin/HEAD`.

#### Scenario: Pull on main

- **WHEN** `sitesync pull` runs on the default branch
- **THEN** it exits 2, writes nothing, and says to pull on a branch

#### Scenario: A repeated cursor

- **WHEN** an adapter returns the same cursor twice in one collection's pull
- **THEN** `pull` stops, changes no row file, and exits 2

#### Scenario: A copy that only links

- **WHEN** `ratings` gives `pages` a link to `chatgpt`, and `pull --from pages` runs
- **THEN** the `pages` adapter is never asked for `ratings`

#### Scenario: The data checkout is on its default branch

- **WHEN** a site has `data`, the site's checkout is on a feature branch, and the data checkout is on its default branch
- **THEN** `pull` exits 2, writes nothing, and says to pull on a branch of the data checkout

#### Scenario: The app checkout is on its default branch

- **WHEN** a site has `data`, the site's checkout is on its default branch, and the data checkout is on a branch
- **THEN** `pull` runs
