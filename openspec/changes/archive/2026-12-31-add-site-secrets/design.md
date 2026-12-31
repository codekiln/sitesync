# Design

## Decisions

### The declaration lives in `sitesync.json`, under `secrets`

A secret is declared in the manifest's top-level `secrets` object, keyed by its name, with `purpose` and `on`.

- Why: `check` already reads this file strictly and refuses an unknown key, and a feature, which is where a secret is consumed, is declared in the same file. One file keeps the cross-check between a feature and its secrets inside one parse.
- Alternative: a separate `secrets.json` beside the manifest. Rejected: a second file to find, read and keep in step, for no rule that the manifest cannot hold.
- Consequence: a build that ships `sitesync.json`, as a build that uses features must, also ships the secrets' names, purposes and reasons. These are not secret, and the guide says to write them for a public reader.

### Answers are `"use"`, `"not-needed"` and `{"unsupported": true, "reason": …}`

- `use`: the copy's host holds the secret.
- `not-needed`: the copy works without it, for example because the host serves the ability through the reader's own account.
- `unsupported`: the copy cannot hold it. Only this answer needs a reason, because only this answer limits what the site can do on that copy, as `none` and `link` need one for collections and features.
- Alternative: reuse `link` and `none`. Rejected: a secret is not something a reader is sent elsewhere for, and `none` blurs "not needed here" with "cannot live here", which the feature cross-check must tell apart.

### A feature lists the secrets it needs

A feature gains an optional `secrets` list. For each copy where the feature is `use`, no listed secret may be `unsupported` on that copy. The feature's `link` or `none` on a copy is its declared fallback, so a secret that a copy cannot hold forces the feature off that copy.

- Why on the feature: the feature knows what it consumes, and the rule is checked beside the feature's own link checks.
- Alternative: a secret lists the features that use it. Rejected: a secret may serve no feature, such as an upload key a local launcher reads, and the list would point the wrong way for the check.
- `not-needed` on a copy that uses the feature is accepted: on a Claude artifact the model call needs no key, while the ChatGPT copy of the same feature does.

### A secret's name is an environment variable name

Names are 1 to 64 uppercase letters, digits and `_`, starting with a letter. Cloudflare Workers, ChatGPT Sites and GitHub Actions all name secrets this way, so the declared name is the name the owner sets on the host. Because collection and feature names are lowercase, a secret's name cannot clash with them.

### `check` refuses what would hold a value

The core never reads a secret, so `check` cannot prove a manifest holds none. It refuses the likely mistakes:

- keys that would hold a value (`value`, `values`, `default`, `secret`, `token`, `key`, `password`), with a message that the manifest names secrets and never holds one;
- a name, purpose or reason holding a word of 20 or more ASCII letters and digits that mixes both, or `-----BEGIN`.

The message names the field and never repeats the text, so the refused value is not printed into a terminal or CI log. A 40-character commit hash in a purpose is refused too; the guide says to write purposes in words.

### `check` prints names and answers only

Each secret gets one line, `NAME (secret): copy answer; …`, indented two spaces, after the features. The purpose and reasons stay out of the output, as a feature's reasons do.

### No adapter, protocol, plan or build change

The declaration does not reach an adapter. Delivering, checking, rotating or backing up a value is the job of a tool outside sitesync, which can read this declaration.

## Context

`features` (from the add-host-abilities change) set the pattern this change follows: an `on` object that answers every copy, strict parsing in `crates/sitesync-sdk/src/manifest.rs` with one error per problem, and a summary line per entry in `check`. The core opens no network connection and reads no credential ([docs/security.md](../../../../docs/security.md)); this change keeps that.

## Goals / Non-Goals

**Goals:** one place in git that says which secrets a site needs, which copy uses each, and why a copy cannot hold one; `check` refuses a feature used on a copy that cannot hold its secret.

**Non-Goals:** a secret's kind, rotation plan or backup class; setting, reading, fingerprinting or checking a value on a host; a `portable: false` flag (an `unsupported` answer with its reason says the same); changes to the demo sites.

## Risks / Trade-offs

- [The value heuristic refuses an innocent word, such as a hash] → the message says which field and why, and the guide says to write purposes in words.
- [The heuristic misses a short or punctuated value] → the key refusal catches the common mistake of a `value` key; the repository's identity and live-id hooks still scan commits. `check` cannot prove the absence of a value, and the guide says so.
- [Names and purposes are published with builds that ship the manifest] → they are not secret; the guide says to write nothing private in them.

## Migration Plan

None. `secrets` is optional, so every manifest that passed `check` before still passes.

## Open Questions

None.
