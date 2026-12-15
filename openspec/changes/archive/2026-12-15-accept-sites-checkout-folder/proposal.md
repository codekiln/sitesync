# Proposal

## Why

Version 1.1.7 of the Sites plugin's `site-workflow.mjs` opens a Site's source in `<cwd>/.sites-checkout` when the folder it runs in is empty, and reports that path as `checkout_path`. The ChatGPT adapter accepts only the exact `checkout` folder its `package_site` call names, so a careful agent stops before any write and a publish cannot finish (issue #79).

## What Changes

- The adapter accepts a `package_site` result whose `checkout_path` is the named `checkout` folder or `<checkout>/.sites-checkout`, and checks the staged files and `HEAD` in the folder the result names.
- When the result names `<checkout>/.sites-checkout`, the adapter refuses it unless that folder is a real directory (not a symbolic link) and the named `checkout` folder holds nothing else. A `.sites-checkout-*` leftover from an interrupted helper run is refused.
- The adapter refuses a named `checkout` folder that is a symbolic link.
- Any other `checkout_path` is still refused.
- `docs/adapters.md`, the `sitesync-agent-step` skill and the `chatgpt-adapter` spec tell the agent to use the helper's reported `checkout_path` only when it is one of those two folders.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `chatgpt-adapter`: the `package_site` check accepts the helper's `.sites-checkout` folder inside the named checkout, and refuses a symbolic link, another path, or a leftover temporary folder.

## Impact

- `crates/sitesync-chatgpt/src/publish.rs`: the `package_site` result check.
- `docs/adapters.md`, `.rulesync/skills/sitesync-agent-step/SKILL.md` and its generated copies.
- `openspec/specs/chatgpt-adapter/spec.md`.
