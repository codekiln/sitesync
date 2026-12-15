# Design

## Context

`status` and `pull` requests carry no build, so they can only find and check the artifact by the configured title. `publish` carries the staged folder, which `stage` already checks against the request's digest.

## Goals / Non-Goals

**Goals:** refuse before any write a publish whose page Claude would rewrite; read the page as hostile input.

**Non-Goals:** taking the artifact's title from the page. `status` and `pull` have no page to read, so a title taken from the page on publish would leave them looking for a different title.

## Decisions

- **Refuse, do not adopt.** The configured title stays the one source; publish only checks the page against it. The alternative, a `plan` check in the SDK, would put a host rule in the core.
- **Bounded, small reader.** Read at most 64 KiB of `index.html`, find the first `<title` tag case-insensitively, and take the text up to `</title`. Decode `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;` and numeric references; refuse other named references, a raw `<`, leading or trailing white space, and anything `valid_title` refuses. Refusing is safer than guessing how the host normalizes the title.
- **Where.** The check runs in the publish path right after `stage`, before the first round of calls, so a refused publish asks for nothing.

## Risks / Trade-offs

- [A page whose title the reader decodes differently from the host] → the publish is refused with a message naming the title the adapter read, and the user writes a plainer title.
- [The demo deploy titles each Claude copy `sitesync demo: <site>`, which differs from the demo pages' titles] → such a publish now stops before any write instead of failing after it; aligning those titles is a separate change.
