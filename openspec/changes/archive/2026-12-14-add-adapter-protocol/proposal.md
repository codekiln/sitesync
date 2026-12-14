# Proposal

## Why

sitesync can check a site and merge rows that some other program saved to a file, but it cannot publish a copy or read rows from a host itself. Every publish and every sync still depends on a person or an agent following written steps. A narrow protocol between the core and one program per host lets the core plan and carry out publishes and pulls while each host's details, and its credentials, stay in that host's program.

## What Changes

- A versioned JSON-lines protocol between the core and a host adapter, with the requests `describe`, `status`, `publish` and `pull`. A strict reader refuses unknown keys, oversized lines, deep nesting and rows that claim another host.
- A user configuration file outside the repository maps each copy to the absolute path of its adapter and lists the environment variables that adapter may see. The repository can never choose which program runs.
- An agent step for hosts that publish only through tools in an AI agent's session: an adapter can answer a request with the exact tool calls it needs; the core writes them to a work-order file and stops; an agent makes those calls and saves the raw results; `sitesync resume` hands the results back to the adapter.
- A record per copy in git, and a SHA-256 digest of each build folder, written with the standard library.
- `sitesync plan` writes a plan file of the publishes and pulls to do; `sitesync apply` carries one out.
- `sitesync pull --from COPY` reads rows through the copy's adapter. Every `pull` refuses to run on the default branch (#16).
- A scripted fake adapter for tests, and a hostile adapter suite.

## Capabilities

### New Capabilities

- `adapter-protocol`: the requests and answers between the core and a host adapter, how an adapter is chosen and started, and the agent step.
- `copy-publish`: copy records, build digests, `plan` and `apply`.

### Modified Capabilities

- `row-merge`: `pull` can read rows through an adapter, and refuses to run on the default branch.

## Impact

- New SDK modules for the protocol, the digest, records, plan and apply, and new CLI commands `plan`, `apply` and `resume`, plus `pull --from COPY` without a file.
- Each site gains `records/<copy>.json`, and its build writes `dist/<copy>/`.
- Still no third-party crate. The GitHub Pages adapter (#37) and the AI-host adapters (#5, #6) build on this change but are separate changes.
