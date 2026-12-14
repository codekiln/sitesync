# Spec Delta

## ADDED Requirements

### Requirement: Describe lists the abilities the adapter serves

The adapter's `describe` answer SHALL hold `abilities` with exactly one name, `ai`, and the adapter SHALL refuse a `status` or `publish` request whose `abilities` names any other ability.

#### Scenario: Describe lists ai only

- **WHEN** the adapter receives `{"v":1,"op":"describe"}`
- **THEN** its answer's `abilities` is `["ai"]`

#### Scenario: A publish that asks for uploads

- **WHEN** a publish request holds `"abilities": {"upload": {}}`
- **THEN** the adapter answers `ok:false` and asks for no call

### Requirement: The adapter never handles a model key

The adapter SHALL ask `update_environment_variables` to set only `SITESYNC_DIGEST` and `SITESYNC_COMMIT`, as plain variables, in a form that keeps every other variable, secret or plain, as the Site has it. It SHALL never ask for a call that sets, removes or reads the value of a secret variable.

#### Scenario: A publish for a copy that uses ai

- **WHEN** a publish request holds `"abilities": {"ai": {}}` and the Site holds a secret `OPENAI_API_KEY`
- **THEN** after the publish the Site still holds that secret, and no call the adapter asked for names `OPENAI_API_KEY`

### Requirement: A secret's value in a saved result stops the command

When a saved `get_environment_variables` or `update_environment_variables` result holds a value for a variable marked secret, the adapter SHALL answer `ok:false`, SHALL NOT repeat the value in its error, and SHALL say that the work order folder holds a secret and must be deleted and the key rotated.

#### Scenario: A result that shows the key

- **WHEN** a saved result holds `{"key":"OPENAI_API_KEY","value":"sk-fake","is_secret":true}`
- **THEN** the adapter answers `ok:false`, its error names the work order folder and the key's name, and its error does not hold `sk-fake`
