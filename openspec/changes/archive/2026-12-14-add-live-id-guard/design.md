# Design

## Context

See proposal.md for the motivation. Records are `records/<copy>.json` with `address` and `host_id` keys. Claude artifact slugs seen on real accounts are 22 base62 characters; ChatGPT Sites ids are `appgprj_` or `appgver_` followed by 32 lowercase letters and digits; Site hosts sit under `chatgpt.site`. The core must not write outside the site, so it does not keep the list itself.

## Goals / Non-Goals

**Goals:**

- Four checks that each stop a planted live id on their own.
- Plain shell scripts with `grep -F`, so ids that look like patterns match only as text.

**Non-Goals:**

- Making `sitesync apply` or `pull` write the list. The live harness (issue #45) and `live-ids:add` do.
- Catching every UUID. UUIDs are common in ordinary text, so the shape check flags one only inside a `claude.ai/artifact/` address; the live-id list catches the rest.

## Decisions

- **Shapes live in one shell library**, `.mise/lib/live-ids.sh`, sourced by every task, so the add, redact and scan tasks agree on what a real id looks like.
- **The bare slug shape needs upper case, lower case and a digit.** That keeps ordinary identifiers out. About one real slug in fifty has no digit and is missed by the shape; the live-id list still catches it.
- **Pages ids are skipped.** A Pages address is the published site, public by design, and this repository's own records hold one.
- **The allowlist is one file**, `.mise/lib/fake-ids.txt`: exact fake ids, and `path:` lines that exclude generated lock files whose hashes look like slugs. A value whose own text starts with `fake` or holds the label `example` counts as fake without an entry.
- **Redaction is a single pass** over the longest ids first, so a replacement is never itself rewritten; the output is then searched for every listed id. Fakes keep the original's form: a slug becomes `fake` and 18 digits, a UUID keeps its dashes, a host becomes `fake-site-<n>.example.chatgpt.site`.
- **Listed ids shorter than 8 characters are ignored**, so a stray short line cannot match every file.
- **The hook prints file and line, never the id**, so its output can be shared.

## Risks / Trade-offs

- [A real slug lacks a digit] → The live-id list catches it on the maintainer's machine.
- [Another worker's fixtures use realistic-looking fakes] → Add them to the allowlist or name them with `fake` or `example`.
