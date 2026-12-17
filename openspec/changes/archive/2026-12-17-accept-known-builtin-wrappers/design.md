# Design

## Context

`crates/sitesync-claude/src/host.rs` holds one skeleton as `WRAP_HEAD` and `WRAP_TAIL`, and `read_build` computes one host form from it: the build's digest with `index.html` inside the skeleton, each file's SHA-256 and size, and the page title. `artifact.rs` uses that host form in three places: `listing_shows_build` (the listing-only `status`), `files_digest_as_build` (the digest `status` answers) and `confirm` (the read after a publish).

A built-in read on 2026-12-17 returned this head; the tail is unchanged:

```html
<!doctype html><html><head><meta charset=utf8><meta name=viewport content="width=device-width,initial-scale=1,viewport-fit=cover"><style>:root{color-scheme:light;box-sizing:border-box;padding-top:env(safe-area-inset-top,0px);padding-bottom:env(safe-area-inset-bottom,0px)}html{scroll-padding-top:env(safe-area-inset-top,0px)}body{margin:0;padding:0;font:14px -apple-system,BlinkMacSystemFont,sans-serif;background:#fff;color:#000}img{max-width:100%}[hidden]:not([hidden=until-found i]){display:none!important}</style></head><body>
```

## Goals / Non-Goals

**Goals:**

- Built-in publishes record again.
- A copy stored in the older skeleton keeps showing its build, so `plan` lists no publish it does not need.

**Non-Goals:**

- Reading the skeleton out of the stored page. Any text before the build's page would then pass as a skeleton, which lets a writer of the artifact add script to a page that still reads as the build.

## Decisions

- **A list of known skeletons, newest first.** `WRAPPERS` holds each skeleton's head and tail. `read_build` computes one host form per skeleton; `Build` keeps the list. Updating only the constant would make every copy published before 2026-12-17 look changed, so `plan` would publish each one once more, a turn of agent work per copy.
- **Any known host form counts.** `files_digest_as_build` and `confirm` accept the build when the shown digest equals any host form's digest. `listing_shows_build` accepts the listing when it matches any host form. Each skeleton is a fixed string, so only the build's own page inside one of them has that SHA-256; a longer list adds no way to pass a different page.
- **The title comes from the newest host form.** Both skeletons hold no `<title>`, so the title a page read shows comes from the build's own page and is the same in each.
- **The failure message names `WRAPPERS`** and gives the newest wrapped page's SHA-256, so the next change adds a skeleton to the list.

## Risks / Trade-offs

- [The tool changes its skeleton again without notice] → the confirming read still fails with a message that names the list; the fix is one more entry and a test.
- [The list grows] → each entry costs one more SHA-256 of `index.html` per `status`, small next to the read itself. An entry can be dropped once no copy uses it, which the adapter cannot see; entries stay until a maintainer removes them.
