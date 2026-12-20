# Spec Delta

## MODIFIED Requirements

### Requirement: Agent step

When an adapter answers with `needs`, the core SHALL refuse any call whose tool is not in that adapter's allowlist, and any write tool outside a `publish` during `apply`. Otherwise it SHALL write a work order, keep the order's hash in the person's order-hash folder, print the calls, and exit 4. `sitesync resume` SHALL refuse a work order that no longer matches its hash, and for a publish SHALL repeat every check `apply` makes before sending the request again with the saved results.

#### Scenario: An agent finishes a publish

- **WHEN** an adapter answers `publish` with `{"ok":true,"needs":[{"tool":"publish_files","args":{…}}]}`, and an agent makes that call and saves its result in the work order
- **THEN** `sitesync resume` sends the result to the adapter, receives the address and host id, and writes the copy's record

#### Scenario: A changed work order

- **WHEN** a work order's calls are edited after the core wrote it
- **THEN** `sitesync resume` refuses it and exits 2

#### Scenario: A status round asks for a write tool

- **WHEN** an adapter answers `status` with a call to `publish_files`
- **THEN** the core refuses the call, writes no work order, and exits 2

#### Scenario: A tool outside the allowlist

- **WHEN** an adapter's `tools` lists `get_artifact` and `db_list`, and its answer asks for `send_message`
- **THEN** the core refuses the call and exits 2

## ADDED Requirements

### Requirement: A work order's hash lives outside the repository

The core SHALL keep each work order's hash in `<orders>/<id>`: `$XDG_STATE_HOME/sitesync/orders` for an absolute `XDG_STATE_HOME`, else `$HOME/.local/state/sitesync/orders`. Only the environment SHALL choose `<orders>`, never a flag or the exit-4 line. `order show`, `result` and `resume` SHALL accept an order only when its hash in `<orders>` matches, and a refusal for a missing hash SHALL name the folder looked in.

#### Scenario: A forged order with its hash committed in the site folder

- **WHEN** a repository holds `site/.sitesync/work/<id>/order.json` and a matching `site/.sitesync/orders/<id>`, and the person's `<orders>` folder holds no `<id>`
- **THEN** `sitesync order show` and `sitesync resume` refuse the order, print no tool call, start no adapter, name the `<orders>` folder they looked in, and exit 2

#### Scenario: An order from an older sitesync

- **WHEN** `sitesync resume` reads an order an older sitesync wrote, whose hash is in `<state>/orders/<id>` only
- **THEN** it says no hash is kept for the order in `<orders>`, that an older sitesync may have written it, and to run the command again, and exits 2

#### Scenario: An agent's shell sets another state home

- **WHEN** `sitesync plan` stops with exit 4, and the agent's shell runs `sitesync order show ORDER` with another `XDG_STATE_HOME`
- **THEN** `order show` refuses the order and names the folder it looked in, so the agent can show the person why it stopped

### Requirement: The order-hash folder is the person's own

When writing or reading a work order, the core SHALL refuse an `<orders>` folder or hash file that lies inside the site's working tree or the order's state folder, passes through a symbolic link, or that a user other than its owner can write.

#### Scenario: The order-hash folder lies inside the checkout

- **WHEN** `XDG_STATE_HOME` names a folder inside the site's working tree, and that folder holds a matching hash for an order in the repository
- **THEN** `sitesync order show` refuses the order because the hash folder lies inside the working tree, and exits 2
