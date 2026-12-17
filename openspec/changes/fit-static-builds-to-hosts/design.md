# Design

## Context

Issue [#123](https://github.com/codekiln/sitesync/issues/123) measured why a Quartz garden publishes to a ChatGPT Site and fails on a Claude artifact: a version holds at most 511 files, and the artifact host answers 404 for a link without `.html`, which is how Quartz writes most page links. On 2026-12-17 one section of a private Quartz garden (one folder, a meeting series of 17 pages) was published with sitesync to a private Claude artifact and a private ChatGPT Site, and both copies were clicked through. This document records what that test found and decides where each fix belongs.

### How each host finds a path

| Request | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| `a/b` where `a/b.html` exists | 404 | 200, serves `a/b.html` | 200, serves `a/b.html` |
| `a/b.html` | 200 | redirect to `a/b`, then 200 | 200 |
| `a/b` where `a/b/index.html` exists | redirect to `a/b/` | 200 | 301 to `a/b/` |
| `/a/b.html` (root-relative) | wrong: the copy is served below `/_f/<version>/` | 200 | 200 for a user site; a project site is below `/<repo>/` |
| File types | a fixed list of web types (`.vtt` refused) | any | any |

The Claude result comes from a probe artifact and the section's artifact, the ChatGPT result from `fetch` calls on the test Site, and the Pages result from `curl` against a public Pages site, all on 2026-12-17. A redirect from `a/b` to `a/b/` breaks a page that uses relative links, because the browser resolves them from the new folder.

### What each host takes

| Limit | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| Files | 255 per publish, 511 per version | none published; sitesync's own limit is 100,000 | none published |
| One file | 23 MB | none published | 100 MiB, git's block on github.com |
| One copy | 64 MB per publish, 256 MB per version | none published; sitesync's own limit is 1 GiB | 1 GB published site; 1 GB recommended for the source repository |
| Deploy | none published | none published | 10-minute timeout; soft limit of 10 builds an hour, which a custom Actions workflow is exempt from |
| Traffic | none published | none published | soft limit of 100 GB a month; HTTP 429 when rate limited |
| Who can read | the owner, or people it is shared with | the owner, or people it is shared with | anyone, or, on GitHub Enterprise Cloud, people with read access to the repository |

Sources:

- Claude: the description of Claude Code's built-in `Artifact` tool, read again on 2026-12-17. The per-file limit read 15 MB for binary and 16 MB for text files earlier the same day, as #123 records, and 23 MB later. The values change without notice, which is why the adapter, not the core, owns them.
- ChatGPT: OpenAI's help article [Creating and using ChatGPT Sites](https://help.openai.com/en/articles/20001339) states no file or size limit. Sites run on Cloudflare Workers, whose [limits page](https://developers.cloudflare.com/workers/platform/limits/) allows 20,000 static files per version and 25 MiB per file, but OpenAI does not say that those limits apply.
- Pages: GitHub's [GitHub Pages limits](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits), [Changing the visibility of your GitHub Pages site](https://docs.github.com/en/pages/getting-started-with-github-pages/changing-the-visibility-of-your-github-pages-site), and [About large files on GitHub](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github). GitHub Enterprise Cloud's privately published Pages use the same usage limits as public Pages: the limits page gives one list for both. A private site is served on a subdomain that GitHub chooses, and the reader signs in through GitHub first.

### The test build

| Build | Files | HTML pages | Bytes | Fits a Claude artifact |
| --- | --- | --- | --- | --- |
| Whole garden, as Quartz writes it | 1,584 | 767 | 48 MB | no |
| Whole garden, links rewritten, no preview images, unserved types dropped | 921 | 767 | 40 MB | no: 921 files against 511 |
| One section, links rewritten, no preview images | 89 | 19 | 3.1 MB | yes |

The section's 89 files are 50 shared files (Quartz's CSS, scripts, fonts and search index) and 39 of the section's own (17 pages, 15 images, 7 data files). The 650 preview images are the Open Graph images Quartz makes for link previews, one `.webp` per page; a reader inside an artifact never sees them.

## Goals / Non-Goals

**Goals:**

- A site's owner learns at `plan`, before any write, that a copy's build will not work on its host, and which files or links are the cause.
- The Claude adapter publishes every build the host can hold, up to 511 files.
- A guide shows how a static site generator's build becomes a build that works on all three hosts.

**Non-Goals:**

- sitesync does not rewrite, add to or drop files from a build. A copy's build stays the site's own output, so the digest sitesync records is the digest of what the site built.
- No Quartz plugin in this repository, and no knowledge of any one generator in the SDK.
- No size limits reported for the ChatGPT and Pages adapters in this change.

## Decisions

### 1. Links are fixed in the site's own build, not in sitesync

Quartz has no setting that writes links with `.html`. Its path helpers strip the extension from every link, and its explorer, search, graph and page router build links in the browser from `static/contentIndex.json`, so a rewrite of the HTML files alone still leaves broken links on the client.

The test used a post-build step in the site's repository that:

- rewrites each internal `href` and `src` to name a real file: `x` becomes `x.html`, a folder `x` becomes `x/`;
- adds one small script, loaded first on every page, that finds the copy's real root from its own address and corrects the links Quartz makes in the browser, including root-relative ones, before they are followed or fetched;
- for a section build, copies only that section's pages and the shared files, filters the search index to the section, points links to other sections at the Pages copy, and makes the root `index.html` open the section.

With it, every link tried on the artifact opened its page: explorer entries, links in the text, breadcrumbs, backlinks and the home link. The same build also works unchanged on a ChatGPT Site and on Pages, because both serve `x.html` when asked for it.

The step belongs to the site because it depends on the generator: which attributes hold links, which client scripts build them, what the search index looks like. sitesync's rule is already that the site's own build writes `dist/<copy>/`. Rejected alternatives:

- A sitesync transform. It would put HTML rewriting and generator-specific knowledge in the core, and the recorded digest would no longer be the site's build.
- Moving each page to `x/index.html` so that `x/` works. The artifact host redirects `x` to `x/`, which breaks each page's relative links, and Quartz's client still writes `x` without the slash.
- A Quartz setting. None exists in Quartz v5.0.0.

### 2. sitesync checks what the host will refuse, before any write

`describe` gains optional `limits.files`, `limits.file_bytes`, `limits.types` and `paths`. `plan` and `check --adapters` refuse a copy whose build breaks them, and on an exact-path host also check every internal link in the build's HTML. The check reads only `href` and `src`, with the standard library, and fetches nothing. A link check is the part sitesync can do for every generator. Without it a build publishes successfully and most pages fail only when a reader clicks.

Rejected: checking only in the Claude adapter. The adapter sees the build only at `publish`, after `apply` may already have written other copies, and the same check is needed for any future host that serves exact paths.

### 3. Preview images stay out of the Claude copy

The Open Graph images are 650 of the whole garden's 1,584 files and serve only link previews on other sites. The Claude copy turns them off in Quartz (`@quartz-community/og-image` with `enabled: false`) or drops them in the post-build step. The Pages copy can keep them. This is a site-build choice; sitesync's file-count check reports when it matters.

### 4. A large site becomes one Claude artifact per section

The whole garden does not fit one artifact even after decisions 1 and 3: 921 files against 511. Each section the owner wants on Claude becomes its own sitesync site with its own Claude copy, built by the post-build step's section mode. Links to other sections point at the Pages copy, which holds the whole garden. sitesync needs no new manifest feature for this: a section is a site.

Rejected: splitting one copy across several artifacts automatically. Links between artifacts cross origins the host chooses per version, so a page in one could not reliably link into another, and the owner would lose the one-copy-one-host rule.

### 5. The Claude adapter uses the built-in tool's limits and several publishes

The adapter's `MAX_FILES = 256` and `MAX_FILE_BYTES = 32 MiB` are the connector's limits, and the built-in tool's are lower. The adapter reports and checks the built-in limits, and a build of 256 to 511 files goes up in more than one `publish_artifact` call to the same artifact, as the tool's description allows: each later publish adds to the files already there. The confirming read still decides whether a record is written, so a publish that stops halfway writes none.

## How far each approach grows

| Approach | Today | Room to grow |
| --- | --- | --- |
| Whole garden on Pages | 48 MB, 1,584 files | about 20 times, to the 1 GB published-site limit; no file-count limit; deploys must finish in 10 minutes |
| Whole garden on a ChatGPT Site | 48 MB, 1,584 files | about 20 times, to sitesync's own 1 GiB limit; OpenAI states no limit |
| Whole garden on one Claude artifact | does not fit | none: 921 files against 511 even with decisions 1 and 3 |
| One section per Claude artifact | 89 files, 3.1 MB | about 460 files for the section's own pages: 511 less the 50 shared files. At the section's current 8 files a meeting, about 50 more meetings. The 64 MB-per-publish and 256 MB-per-version limits are far off |

Until #132 "Raise the build limit to 1 GiB so sitesync accepts what GitHub Pages and ChatGPT Sites accept", sitesync refused any build over 64 MiB, which would have stopped the whole garden at about 1.3 times its size on both Pages and a ChatGPT Site. No host set that limit. sitesync now accepts up to 1 GiB, at or above Pages' own limit.

## Risks / Trade-offs

- **The host's limits change.** The per-file limit changed during the test day. → The adapter owns the values, and a refusal from the host still stops the publish; the confirming read means no record is written for a partial publish.
- **The link check rejects a build that works.** A page may hold a link that only a client script follows after rewriting it. → The check counts such a link as broken; the guide tells the owner to make the build's own HTML name real files, which the test showed is enough.
- **The post-build step lives outside sitesync.** Each generator needs its own. → `docs/static-sites.md` describes what the step must do, with the Quartz case as its example, and sitesync's check confirms the result.
- **Off-section links lead to a site some readers cannot open.** On a private Pages site, a reader without repository access sees a GitHub sign-in page. → That is the Pages site's own access rule; the guide says so.

## Migration Plan

No migration. Adapters that do not report the new keys behave as before. The Claude adapter newly accepts builds of 257 to 511 files.

## Open Questions

None. The test answered which fixes are needed and where they belong; the decisions above are within the project's existing rules.
