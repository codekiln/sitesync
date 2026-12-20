# Proposal

## Why

sitesync keeps each work order's hash in `<state>/orders/<id>`, and the state folder is `SITE/.sitesync/` unless `--state` names another. A repository can therefore carry a forged order with a matching hash, and `sitesync order show` prints the forged order's tool calls to an agent ([#166 Keep each work order's hash outside the repository](https://github.com/codekiln/sitesync/issues/166)). Since [#151 resume reads the default adapters file](https://github.com/codekiln/sitesync/issues/151), a forged order can no longer choose the adapter, but it can still put tool calls in front of an agent.

## What Changes

- **BREAKING** The core keeps each order's hash in the person's order-hash folder, `$XDG_STATE_HOME/sitesync/orders/<id>`, or `~/.local/state/sitesync/orders/<id>` when `XDG_STATE_HOME` is unset. It no longer writes `<state>/orders/<id>`. An order written by an older sitesync has no hash there, so `order show`, `result` and `resume` refuse it and say to run the command again.
- `order show`, `result` and `resume` look for the hash only in that folder, which the CLI finds from the environment. No command takes the folder as a flag, and the exit-4 line is unchanged, so text in a repository cannot point sitesync at another folder.
- The core refuses an order-hash folder or hash file that lies inside the site's working tree or the order's state folder, passes through a symbolic link, or that a user other than its owner can write.
- A refusal for a missing hash names the folder sitesync looked in.
- The `sitesync-agent-step` skill tells the agent to run sitesync without changing `HOME` or `XDG_STATE_HOME`.
- `docs/security.md` says a repository can no longer vouch for an order, and that an agent with write access to the person's state folder still can.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `adapter-protocol`: where the agent step keeps an order's hash, and which hash `order show`, `result` and `resume` accept.

## Impact

- `crates/sitesync-sdk/src/agent.rs`: `write_order`, `read_order`, `finish` take the order-hash folder; a `locate_orders` helper beside `adapter::locate`.
- `crates/sitesync/src/main.rs`: finds the folder from `XDG_STATE_HOME` and `HOME` and passes it to the SDK.
- `crates/sitesync-live`: passes the same folder, from its `Env`.
- `.rulesync/skills/sitesync-agent-step/SKILL.md` and its generated copies, `docs/adapters.md`, `docs/security.md`.
- Unfinished work orders from an older sitesync must be written again.
