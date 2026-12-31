# Proposal

## Why

A site published to several hosts needs secrets on some copies and can hold none on others, such as an API key a ChatGPT Site's route calls, while a static Pages copy runs no server code. Nothing in git says which secrets a site needs, which copy uses each one, or why a copy cannot hold one, so each secret is set by hand on each host and a copy that lacks one shows a broken feature. See [#253 Declare a site's secrets once, with an answer for each copy](https://github.com/codekiln/sitesync/issues/253).

## What Changes

- The manifest gains an optional `secrets` object. Each secret has a name in the form hosts use for environment variables, a `purpose`, and, for every copy, `"use"`, `"not-needed"` or `{"unsupported": true, "reason": …}`.
- A feature may list the secrets it needs in `secrets`. Where a copy uses the feature, none of those secrets may be `unsupported` on that copy; the feature's `link` or `none` there is its declared fallback.
- `sitesync check` refuses a secret with no answer for some copy, an unknown answer, an `unsupported` without a reason, a secret no copy uses, a feature that names an undeclared secret, and any key or text that would hold a secret's value. It prints one line per secret.
- The declaration holds names, purposes and answers only. sitesync never holds, reads, sends or checks a secret's value, and no request to an adapter changes.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `site-check`: the manifest parser accepts and checks `secrets`, a feature's `secrets`, and `check` prints each secret.

## Impact

- `crates/sitesync-sdk/src/manifest.rs`: the `secrets` parser and the feature cross-check.
- `crates/sitesync-sdk/src/site.rs` and `crates/sitesync/src/main.rs`: a summary line per secret in `check`.
- Tests in `crates/sitesync-sdk/tests/` and `crates/sitesync/tests/`, on made-up manifests.
- `docs/manifest.md` documents the key; `docs/abilities.md` and `docs/security.md` point to it.
- A manifest that sitesync refused before, because `secrets` was an unknown key, may now pass `check`. Every manifest that passed before still passes. No adapter, protocol or build changes.
