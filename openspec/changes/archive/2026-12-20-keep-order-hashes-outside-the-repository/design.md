# Design

## Context

`write_order` in `crates/sitesync-sdk/src/agent.rs` writes `<state>/work/<id>/order.json` and its SHA-256 to `<state>/orders/<id>`; `read_order` checks the order against that file, and `Loaded::finish` removes it. The state folder is `SITE/.sitesync/`, with a `.gitignore` of `*`, unless `--state` names another. The CLI already finds the adapters file from `XDG_CONFIG_HOME` and `HOME` and passes it to the SDK through `adapter::locate`, and `adapter::check_trusted` already refuses a path inside the working tree, through a link, or writable by another user. `sitesync-live` keeps its own state under `$XDG_STATE_HOME/sitesync`, each site's state in a folder below it.

Before writing this design, two other models reviewed a draft: Claude Fable 5.2 (`claude -p`) and GPT-6.2 Sol (`codex exec`, read-only). Their findings changed the draft in the decisions below.

## Goals / Non-Goals

**Goals:**

- A repository cannot vouch for a work order: `order show`, `result` and `resume` refuse any order whose hash is not in the person's own folder.
- Text in a repository, or a pasted exit line, cannot point sitesync at another hash folder.

**Non-Goals:**

- Stopping an agent that can write to the person's state folder from writing a matching hash. `sitesync-live` tells people to start the agent with `--add-dir ~/.local/state/sitesync`, so a steered agent could forge an order there. `docs/security.md` says so.
- Pruning hashes left behind when someone deletes a state folder by hand. They are harmless and small.

## Decisions

### The hash folder comes from the environment alone

The CLI resolves `<orders>` as `$XDG_STATE_HOME/sitesync/orders`, or `$HOME/.local/state/sitesync/orders`, with a new `agent::locate_orders(xdg_state_home, home)` beside `adapter::locate`. No command takes an `--orders` flag and the exit-4 line keeps its two fields.

The draft gave `order show`, `result` and `resume` an `--orders` flag and put the folder in the exit line, as #151 did for the adapters file. Both reviewers found the hole: whoever supplies the order's path can supply the flag too, and point it at a second folder in the checkout that holds a matching hash. The adapters file differs because a wrong adapters file loads silently; a wrong hash folder only refuses, so the agent's shell drifting to another `XDG_STATE_HOME` fails closed. The refusal names the folder it looked in, and the skill tells the agent to leave `HOME` and `XDG_STATE_HOME` alone. Tests set `XDG_STATE_HOME`.

### The hash file is `<orders>/<id>`

Both reviewers recommended the order id alone over the draft's key of a hash of the state folder's path. The id is 32 random hex characters; the order's text already names its site and state folder, and `read_order` already checks them against where the order lies, so a genuine order copied into another checkout still fails. A path-based key would add a confusing refusal when the same folder has two names, such as `/var` and `/private/var` on macOS. `write_new_then_rename` already refuses to replace an existing file, so an id collision fails safely.

### The folder is checked on write and on read

The core runs `adapter::check_trusted` on `<orders>` with the site's working tree, and refuses `<orders>` inside the order's state folder. It does this on write and on read, and requires the hash file to be a regular file, as `order.json` is. The GPT-6.2 Sol review asked for a refusal inside any git working tree; the Fable review found that this refuses a person whose home folder is a repository, and that with no flag, `<orders>` inside a checkout can only come from the person's own environment. The check against the site's own working tree and state folder covers the issue's attack at no cost to such a person.

### The order format version stays 3

The order's text does not change. An order an older sitesync wrote has no hash in `<orders>`, so it fails the missing-hash check; that message adds that an older sitesync may have written the order and to run the command again. The draft raised the version to 4, which would refuse the same orders with no gain.

### `sitesync-live` passes the same folder

`sitesync-live` uses `write_order`, `read_order` and `load_order`, so it passes `locate_orders` from its `Env`, which already holds `state_home` and `home`. Its site state folders lie below `$XDG_STATE_HOME/sitesync`, beside `orders`, not above it, so the state-folder check accepts them.

## Risks / Trade-offs

- [An agent's shell has another `HOME` or `XDG_STATE_HOME`] → Every order command refuses and names the folder; the skill tells the agent to stop and show the person.
- [An agent with write access to the person's state folder forges a hash] → Documented in `docs/security.md`; the skill still refuses a tool the adapter does not use.
- [Unfinished orders stop working after the upgrade] → The refusal says to run the command again; orders are short-lived.

## Migration Plan

Upgrade, then run any stopped `plan`, `apply` or `pull` again. Old `<state>/orders/` folders can be deleted.
