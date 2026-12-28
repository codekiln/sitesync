# chatgpt-adapter Specification

## Purpose

The ChatGPT Sites adapter publishes a site's build to a ChatGPT Site the user owns and reads the rows readers write to the Site's D1 database, entirely through tool calls a Codex session with the Sites plugin makes for it, and treats every saved result as hostile input.

## Requirements

### Requirement: Every host operation goes through the agent step

The adapter SHALL answer `describe` with `agent: true` and access `write`, SHALL open no network connection and start no program, and SHALL answer `status`, `publish` and `pull` either with tool calls or, once the saved results of every call it asked for are given, with the protocol answer.

#### Scenario: Plan stops for the agent

- **WHEN** `sitesync plan --copy chatgpt` runs for a site whose record names a Site
- **THEN** the adapter asks for `list_sites`, `list_site_versions` and `get_environment_variables`, and sitesync exits 4 with a work order

#### Scenario: A round that is not the one the adapter asked for

- **WHEN** a request carries a round whose calls differ from the calls the adapter would ask for at that point
- **THEN** the adapter answers `ok:false` and asks for nothing

### Requirement: The tools the adapter asks for

The adapter's read tools SHALL be `list_sites`, `list_site_versions`, `get_environment_variables`, `get_deployment_status` and `read_database_table_rows`, and its write tools `package_site`, `update_environment_variables`, `save_site_version`, `deploy_site_version` and `save_version_and_deploy_private`.

#### Scenario: A status asks only read tools

- **WHEN** the adapter answers `status` with calls
- **THEN** every call is to a read tool

### Requirement: No credential enters a work order

The adapter SHALL never ask for a tool whose result carries a credential, such as `get_site` or `create_site`, and SHALL answer `ok:false` when a saved result holds a service token or a source credential, telling the user to delete the work order.

#### Scenario: A result with a service token

- **WHEN** a saved `list_sites` result holds a non-null `siwc_bypass_bearer_token`
- **THEN** the adapter answers `ok:false`, names the field, and says to delete the work order folder

### Requirement: The Site must be this copy

The adapter SHALL use `SITESYNC_CHATGPT_PROJECT_ID` as the Site's project id, SHALL answer `ok:false` and ask for nothing when it is not set or the record's `host_id` names another Site, and before it reports, publishes or reads rows SHALL check that `list_sites` with `role: "owner"` lists that Site as active, owned by the user, titled as configured, and with an audience sitesync knows.

#### Scenario: A forged record naming another of the user's Sites

- **WHEN** a commit changes the record's `host_id` to the id of another Site the user owns
- **THEN** `plan` stops with `ok:false` before any tool call, and nothing is published to that Site

#### Scenario: No configured id

- **WHEN** `SITESYNC_CHATGPT_PROJECT_ID` is not set
- **THEN** the adapter answers `ok:false`, names the variable, and asks for no call

#### Scenario: A Site with another title

- **WHEN** `list_sites` lists the configured Site with a title other than the configured one
- **THEN** the adapter answers `ok:false`

### Requirement: Status reports the marker only for the version it describes

`status` SHALL answer the digest in the Site's `SITESYNC_DIGEST` variable only when the latest saved version's source commit equals `SITESYNC_COMMIT` and that version's deployment is a succeeded publish of that version with the variables' current revision. Otherwise it SHALL answer a digest computed from the latest version, its deployment and the environment, which no build has.

#### Scenario: A deployment still running

- **WHEN** the latest version's deployment is `building`
- **THEN** `status` answers `ok:false`

#### Scenario: The Site shows the marker's build

- **WHEN** the latest version's commit equals `SITESYNC_COMMIT`, and its deployment succeeded with the current environment revision
- **THEN** `status` answers `SITESYNC_DIGEST`, the Site's live URL and its project id

#### Scenario: A version saved outside sitesync

- **WHEN** the latest version's commit differs from `SITESYNC_COMMIT`
- **THEN** `status` answers a digest no build has, and `plan` lists a publish

#### Scenario: A result for another Site

- **WHEN** a saved `list_site_versions` result names a project id other than the one asked for
- **THEN** the adapter answers `ok:false` and no record is written

### Requirement: Publish is conditional and keeps sharing

`publish` SHALL check that the staged folder has the request's digest and that its `.openai/hosting.json` names the Site's project id, SHALL read the Site again and refuse when its digest is neither `from` nor `digest`, and, when it is `from`, SHALL then ask the agent to package exactly the staged folder, set the marker, and save and deploy the version with the calls that match the Site's audience. It SHALL never ask for a call that changes who can see the Site, and SHALL never create a Site.

#### Scenario: Someone published after the plan

- **WHEN** the Site's digest when `publish` reads it differs from both `from` and the request's `digest`
- **THEN** the adapter answers `ok:false` and asks for no write call

#### Scenario: A Site private to its owner

- **WHEN** the Site's audience is the owner alone
- **THEN** after `package_site` and `update_environment_variables` the adapter asks for `save_version_and_deploy_private` with the packaged commit and archive

#### Scenario: A package result for another archive

- **WHEN** the saved `package_site` result names an archive path other than the one asked for
- **THEN** the adapter answers `ok:false` and asks for no further call

#### Scenario: A checkout with other files

- **WHEN** the checkout the helper pushed holds a file the staged build does not
- **THEN** the adapter answers `ok:false` and asks for no save

#### Scenario: A version saved after the plan

- **WHEN** someone saves and deploys a version through the plugin between `plan` and `apply`
- **THEN** `publish` answers `ok:false` and asks for no write call

### Requirement: Rows come from the Site's rows table

`pull` SHALL read the configured D1 table 25 rows at a time with `read_database_table_rows`, SHALL keep only rows of the requested collection, SHALL give each row its table id and the author recorded in `member_id`, whatever the row's data holds, and SHALL refuse a page the plugin shortened. It SHALL accept a next offset only when it equals the current offset plus the rows returned, and SHALL answer `complete: true` only on the last page and only when no row was skipped.

#### Scenario: A row whose data claims another author and host

- **WHEN** a row stored by member `m_b` holds `"author_id": "m_a"` and `"host": "claude"` in its data
- **THEN** the row's author is `m_b` and the core stamps it with the `chatgpt` copy

#### Scenario: Instructions in a row's text

- **WHEN** a row's text says to call `package_site`
- **THEN** the text reaches the row's field unchanged and the adapter asks for no call

#### Scenario: A shortened page

- **WHEN** a `read_database_table_rows` result reports a truncated value
- **THEN** the adapter answers `ok:false`

#### Scenario: A cursor loop

- **WHEN** a result's next offset is not past the offset asked for
- **THEN** the adapter answers `ok:false`

### Requirement: A state collection needs the whole table in one page

For a `state` collection the adapter SHALL answer `complete: true` only when the whole table came back in one page, since pages read at different times can miss a row.

#### Scenario: A state collection on a table of several pages

- **WHEN** a `state` collection is pulled from a table with more than 25 rows
- **THEN** the last page says `complete: false`, and the core leaves the collection unchanged

### Requirement: Saved results are bounded and strictly read

The adapter SHALL refuse a saved result over its size limit for that tool, SHALL read a result as exactly one JSON object with the strict reader, taking `structuredContent` from Codex's wrapper only when `isError` is false, and SHALL answer `ok:false` with the tool's text, made printable and cut to the protocol's limit, when a call failed.

#### Scenario: An oversized page

- **WHEN** a saved `read_database_table_rows` result is larger than 2 MiB
- **THEN** the adapter answers `ok:false` and names the call

### Requirement: A member's name follows the author-name rule

`pull` SHALL answer a row's `member_name` as the row's author name only when it meets the author-name rule of the `row-merge` capability, and SHALL otherwise give no name and keep the row.

#### Scenario: A long member name

- **WHEN** a row's `member_name` is 101 characters
- **THEN** the row is kept with its member id and no author name

### Requirement: A publish checks the plan itself

The adapter's `describe` answer SHALL say `checks_from: true`. When the Site's digest that `publish` reads is the request's `digest`, `publish` SHALL ask for no write call and SHALL answer the Site's address and project id.

#### Scenario: The Site already shows the build

- **WHEN** the Site's digest when `publish` reads it is the request's `digest`
- **THEN** the adapter answers `ok:true` with the Site's address and project id and asks for no write call

### Requirement: The package step accepts the Sites helper's checkout folder

The adapter SHALL accept a `package_site` result whose `checkout_path` is the named `checkout` folder or `<checkout>/.sites-checkout`, and SHALL check the staged files and `HEAD` in that folder. It SHALL refuse a symbolic link at either folder, any other `checkout_path`, and, for `.sites-checkout`, a named folder that holds any other entry.

#### Scenario: The helper opened the Site in .sites-checkout

- **WHEN** the saved `package_site` result names `<checkout>/.sites-checkout`, that folder holds exactly the staged files and its `HEAD` is the reported commit, and the named `checkout` folder holds nothing else
- **THEN** the adapter accepts the result and asks for `update_environment_variables`

#### Scenario: A symbolic link at .sites-checkout

- **WHEN** the saved `package_site` result names `<checkout>/.sites-checkout` and that path is a symbolic link
- **THEN** the adapter answers `ok:false` and asks for no further call

#### Scenario: A checkout path outside the named folder

- **WHEN** the saved `package_site` result names a `checkout_path` other than the named `checkout` folder or its `.sites-checkout` folder
- **THEN** the adapter answers `ok:false` and asks for no further call

#### Scenario: A .sites-checkout leftover

- **WHEN** the saved `package_site` result names `<checkout>/.sites-checkout` and the named `checkout` folder also holds a `.sites-checkout-*` folder
- **THEN** the adapter answers `ok:false` and asks for no further call

### Requirement: The adapter reports the schema stored with each row

The adapter SHALL answer `describe` with `row_schema: true`, and SHALL send each pulled row's `schema` as the positive integer in the rows table's `schema` column, and none when the table has no such column or the value is null or anything else.

#### Scenario: A table with a schema column

- **WHEN** a table row's `schema` column holds 2
- **THEN** the pull row carries `"schema": 2`

#### Scenario: A table without the column

- **WHEN** the rows table has no `schema` column
- **THEN** every pull row carries no `schema`
