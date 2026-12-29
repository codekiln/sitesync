## ADDED Requirements

### Requirement: A run reports each copy's outcome on its last line

A run that reaches the copies SHALL end with one line on standard output, `reconcile: deployed: D; queued: Q; current: C`, each list naming the copies in that state, or `none`, whether or not deployments are reported to GitHub. A copy SHALL be listed as deployed only when its record was pushed, and as queued only when nothing was published or pushed for it.

#### Scenario: A Pages copy and a Claude copy without GitHub

- **WHEN** the reconciler runs with `RECONCILE_DEPLOYMENTS=none` for a Pages copy the host can take and a Claude copy whose plan exits 4
- **THEN** it exits 4, its last line reads `reconcile: deployed: pages; queued: claude; current: none`, the data repository holds a record for the Pages copy only, and the host took no publish for the Claude copy

#### Scenario: A rerun with the Claude copy still waiting

- **WHEN** the reconciler runs again with nothing new
- **THEN** its last line reads `reconcile: deployed: none; queued: claude; current: pages`

### Requirement: A build of a site with data reads only the approved export

For a site with data, the reconciler's build SHALL be able to see only the rows `sitesync export` writes, which hold only collections marked `"publish": true`. A synthetic check SHALL fail when a build file holds a row of a private collection.

#### Scenario: A private collection

- **WHEN** the data repository holds rows of a published collection and of a private one, and the build copies the export
- **THEN** no build file holds a private row and the host shows the build's digest

#### Scenario: A build that reads the data clone

- **WHEN** the build also copies the private collection's file from the data clone
- **THEN** the synthetic check reports that the build read a private row

### Requirement: A row merged alone keeps the build's source version

When only the data repository changes, the reconciler SHALL publish the new build, and the build's stamp SHALL name the same source commit and version as before.

#### Scenario: A data-only change

- **WHEN** a row of a published collection merges into the data repository and the reconciler runs with a stamped build
- **THEN** the Pages copy is deployed again with a new digest, its stamp's source commit and version are unchanged, and nothing is pushed to the code repository

### Requirement: A status sends no private address

`RECONCILE_ADDRESSES` SHALL choose whether a `success` status carries the copy's address from its record (`record`, the default for a site without data) or none (`none`). For a site with data the default SHALL be `none`, and the reconciler SHALL refuse `record` with status 2 before it fetches, builds or publishes anything.

#### Scenario: A site with data

- **WHEN** a site with data is deployed with GitHub reporting on
- **THEN** its statuses end `success` and no call to `gh` carries an `environment_url` or the copy's address

#### Scenario: A site with data asked to send its address

- **WHEN** the reconciler runs for a site with data with `RECONCILE_ADDRESSES=record`
- **THEN** it exits 2, names the private data repository, publishes nothing and calls `gh` no time

#### Scenario: A private copy without data

- **WHEN** a site without data is deployed with `RECONCILE_ADDRESSES=none`
- **THEN** its statuses end `success` and none carries an `environment_url`
