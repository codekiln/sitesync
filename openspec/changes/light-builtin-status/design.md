# Design

## Context

`status` for a built-in copy makes two rounds: `read_artifact` with `list_artifact_files`, then `read_artifact_files` for every listed path, so it can compute the build digest from full SHA-256 values. An earlier design kept the full read because `status` had no build to compare the listing's prefixes with. The `status_build` request keys now carry the build's folder and digest, and the adapter already computes the build's host form, with `index.html` inside the built-in tool's wrapper.

## Goals / Non-Goals

**Goals:**

- A `plan` of a built-in copy that already shows its build reads one small listing and no page.

**Non-Goals:**

- Lighter reads in `publish`. The `Artifact` tool republishes only a version the session has read in full, so a publish still reads the page.

## Decisions

- **Prefix and size per file.** The listing shows each file's size and the first 32 hexadecimal digits of its SHA-256. A writer of the artifact who wants another file to match a known 128-bit prefix needs about 2^128 tries, so a match is treated as the build's file. A file listed without a SHA-256 never matches.
- **Only with a record.** The record's slug and address were written together after a full read. A slug and address from `SITESYNC_CLAUDE_SLUG` and `SITESYNC_CLAUDE_URL` alone take the full read. The listing does not show the slug, so a record edited to pair the copy's address with another slug passes `status`; `status` then writes nothing, and `pull` and `restore` make the full read, which refuses the pair.
- **Title from the stored form.** The build's title is read from the wrapped page with the same rule as a page read: one `<title>` before any inline SVG, within the first 64 KiB. A build whose title differs from the configured one takes the full read, which reports it.
- **Fallback asks for the listing again.** The full read keeps its own round structure, so its versions are compared within one round. Reusing the first listing would save a round on a changed build. The second opinion (claude-fable-5-2) suggested it; it is left for later to keep the full read unchanged.
- **A connector result falls back.** A connector copy with a record and the build costs one more round.

## Risks / Trade-offs

- [The listing's wording changes] → the listing parser fails `status` as it does for the full read; a well-formed listing that differs only falls back.
- [A changed build costs three rounds] → one more agent turn per plan that finds a change.
