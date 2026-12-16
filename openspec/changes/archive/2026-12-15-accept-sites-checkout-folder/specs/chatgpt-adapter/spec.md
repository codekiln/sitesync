# Spec Delta

## ADDED Requirements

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
