# Design

## Context

See proposal.md for the problem. `site/shared/sitesync.js` fetches `data/<collection>.jsonl` for every collection that reaches git, on every copy, and fetches `ai/<feature>.md` for an `ai` feature on Claude. The Claude adapter's `SERVED_TYPES` holds `.txt` but not `.jsonl` or `.md`. Its only source is the description of Claude Code's `Artifact` tool, which names no list; the host refused `.vtt`, a standard web type, on 2026-12-17.

## Goals / Non-Goals

**Goals:** every demo copy passes `check --adapters`; a fork that builds with `--forms` links to its own Pages; CI catches a regression.

**Non-Goals:** changing the core build-fit check, the adapters, or row merging; publishing to any host.

## Decisions

1. **Keep the git rows in every build.** The page shows the rows git holds on every copy. The chat demo's `channels` and the docs demo's `blocks` are `none` on Claude and exist only in git, so leaving the rows out of a host build would empty those pages. Alternative rejected: drop `data/` from Claude and ChatGPT builds.
2. **Do not widen `SERVED_TYPES`.** No repository source says the artifact host serves `.jsonl` or `.md`, and it refused a type that is standard. Adding them would make the check pass while the artifact might still fail to load the files.
3. **Rename to `.txt` on Claude only, named by a page tag.** `.txt` is in the served list, and the module reads both files with `text()`, so the content type does not matter. A tag set by the build keeps the module host-neutral and lets any site built with it opt in. The module accepts only the exact value `.txt`, so a changed tag cannot point a fetch at another path. Alternative rejected: tie the suffix to `sitesync-host = claude` in the module, which would break a site whose Claude build does not rename.
4. **Write the home link per copy at build time.** `../` is right on Pages under any prefix. Claude and ChatGPT copies hold no page above the demo, so the build points the link at the Pages home derived from the `sitesync-forms` tag, which `--forms` already sets per repository. Alternatives rejected: a fixed upstream address in each demo, as the piece has, which points a fork at the upstream site; leaving the link out, which drops the way back to the other demos.
5. **`site:fit` builds in a scratch copy of each demo** under the cache folder, so it changes nothing under `site/` and does not race `browser:piece`, which builds into `site/piece/dist/`.

## Risks / Trade-offs

- [A Pages site on a custom domain] → the derived home is the `github.io` address, which GitHub redirects; documented in `docs/static-sites.md`.
- [A future text file the page fetches under another unserved type] → `site:fit` fails on it, naming the file.
