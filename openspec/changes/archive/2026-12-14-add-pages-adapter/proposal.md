# Proposal

## Why

sitesync now has a protocol for host adapters, `plan` and `apply`, but no adapter for a real host, so no copy is published through it. GitHub Pages is the one host that a program can drive alone, with `git` and `gh`, and the demo site still deploys through GitHub's Pages actions. An adapter for Pages makes sitesync publish and sync a real copy end to end, and lets the demo site show it.

## What Changes

- A new program, `sitesync-pages`, in its own workspace crate. It speaks the adapter protocol for GitHub Pages:
  - `publish` writes a site's build to its folder on the Pages branch, with a marker file holding the build digest, and pushes without force.
  - `status` computes the digest of the files the branch holds for the site.
  - `pull` turns issues sent through the site's issue forms into rows, mapping each form's answers to fields with the form's template.
- Several sitesync sites share one Pages site: each publishes to the folder named for it, and one may be the root.
- The demo site's three demos and its home page each get a build that writes `dist/pages/`. The home page becomes a small sitesync site with no collections.
- **BREAKING** for the demo site's hosting: the Pages workflow builds the demos, runs `sitesync plan` and `sitesync apply` for each, and commits the copies' records back to `main`. The repository's Pages source moves from GitHub Actions to the `gh-pages` branch.
- Each issue form adds labels that name its site and collection, so the adapter finds the issues for one collection.
- Docs: the adapter's setup in `docs/adapters.md`, a short "publish your copy to Pages" section in `docs/make-your-own-copy.md`, and the README.

## Capabilities

### New Capabilities

- `pages-adapter`: how the GitHub Pages adapter publishes a build to a shared Pages branch, reports what the branch holds, and reads rows from issue forms.
- `demo-deploy`: how the demo site is built and published through `sitesync plan` and `sitesync apply`.

### Modified Capabilities

- `repository-conventions`: the allowed dependency tree adds the workspace's new crate, `sitesync-pages`.
- `copy-publish`: `sitesync plan --copy COPY` plans only the named copies, so a job that can publish one host can plan a site with several.

## Impact

- New crate `crates/sitesync-pages`, which uses `sitesync-sdk` for JSON and SHA-256 and the standard library alone.
- `.github/workflows/pages.yml` is replaced; `.github/ISSUE_TEMPLATE/*.yml` gain labels; the repository gains the labels `site:<name>` and `collection:<name>`.
- New `site/sitesync.json`, a `site:build` mise task, and `dist/` in `.gitignore`.
- One change to the core: `plan --copy`. The protocol, `apply` and `pull` are unchanged.
