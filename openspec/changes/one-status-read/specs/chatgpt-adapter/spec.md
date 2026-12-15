# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

### Requirement: A publish checks the plan itself

The adapter's `describe` answer SHALL say `checks_from: true`. When the Site's digest that `publish` reads is the request's `digest`, `publish` SHALL ask for no write call and SHALL answer the Site's address and project id.

#### Scenario: The Site already shows the build

- **WHEN** the Site's digest when `publish` reads it is the request's `digest`
- **THEN** the adapter answers `ok:true` with the Site's address and project id and asks for no write call
