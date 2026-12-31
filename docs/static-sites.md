# Static site builds

A static site generator, such as Quartz, writes a folder of HTML pages, scripts and images. sitesync publishes that folder to each host as the site's own build wrote it, and checks first that the host can serve it. GitHub Pages and a ChatGPT Site serve a generator's output unchanged. A Claude artifact usually needs a post-build step in the site's repository, and a large site needs one artifact for each section.

Check a site's builds against its hosts before you publish:

```sh
sitesync check site/garden --adapters ~/.local/state/sitesync/adapters.json
```

`sitesync plan` makes the same checks before it asks any host for anything, and stops with exit 2 when a build doesn't fit. Each problem names up to 20 files or links and counts the rest.

## One build per copy

Each copy publishes `SITE/dist/<copy>/`, or `DIR/dist/<copy>/` with `--state DIR`. The site's own build writes each folder, so a copy can hold a build made for its host: a Claude copy with rewritten links and no preview images, beside a Pages copy that holds the generator's output as it is. sitesync records the digest of the folder it published, and never adds, drops or rewrites a file.

## Stamp each build with its version

After the site's build writes a copy's folder, `sitesync stamp` adds three files that say which commit the build came from and what changed:

```sh
sitesync stamp site/chat --out site/chat/dist/pages \
  --input site/chat --input site/shared \
  --repository https://github.com/example-owner/example-app
```

- `sitesync-build.json` holds `source_commit`, the last commit that changed the build's inputs; `source_date_epoch`, that commit's time; `version`, from `git describe --tags --always` of that commit; `label`, the version and the commit's date unless `--label` sets it; and `pull_request` and `issue` links when `--repository` is given and the commit's title ends with `(#N)` or its last line before any Git trailers, such as `Co-authored-by:`, starts with `#N`.
- `sitesync-changelog.json` lists, newest first, up to 100 Conventional Commit titles of the commits that changed the same inputs.
- `sitesync-changelog.html` shows the same list as a page a reader can open. Every value on it is escaped, it holds no script, and its Content-Security-Policy stops it loading anything. With `--repository`, each entry links to its commit and pull request in that repository; the only other link goes back to the site, `./`. The same history always gives the same page.

The inputs are the site folder, or the paths you give with `--input`. Commits that change only `records/`, `dist/` or `.sitesync/` never count, so recording a copy changes nothing. Because every value comes from the source commit and not from the newest commit, a merge that leaves the inputs alone leaves the build, and its digest, the same, and `plan` publishes nothing. The stamp holds no digest of its own build.

`stamp` reads only local git history. It needs full history, so in GitHub Actions give `actions/checkout` `fetch-depth: 0`. It writes nothing, and exits 2, for a shallow clone, uncommitted changes to the inputs, an input outside the checkout, a label or tag holding a character other than letters, digits, spaces and `._:+()/-`, a repository that is not a GitHub address, or a build that already holds any of the three files. `sitesync help stamp` lists every option.

In this repository, `mise run site:build --stamp PROGRAM` stamps each demo build and adds three tags to each page: `sitesync-label`, `sitesync-commit`, and `sitesync-changelog`, the page's path to `sitesync-changelog.html` (`../sitesync-changelog.html` for a page one folder down). `site/shared/sitesync.js` reads those tags and shows "Version LABEL · commit 0123456789ab · Changes" at the foot of the page, where "Changes" links to the changelog page. A page that opens a site gets the line from `openSite`; a page that keeps no rows, such as the piece demo and the home page, calls `showBuild()`. The module links only a tag of exactly that form, so a changed tag cannot point the link elsewhere. The line comes from the tags alone, so showing it fetches nothing.

The GitHub Pages workflow and `mise run demo:deploy` both stamp every build, so the Pages, Claude and ChatGPT copies of each demo carry the line. `mise run site:build-test` stamps every demo's copies in a scratch repository and fails when a page lacks a tag or names a changelog page its build does not hold. Whether a live Claude artifact and a live ChatGPT Site serve `sitesync-changelog.html` as a second page is not yet tested; on a host that does not, the version line still shows and only the link fails.

### Tell readers a newer version is published

On the GitHub Pages copy, a page that opens its site with `openSite` also watches for a newer build. Each time the reader comes back to the tab, the page fetches `sitesync-build.json` from its own build, the folder that holds `sitesync-changelog.html`. When that file names a different `source_commit` than the page's `sitesync-commit` tag, the page shows "A new version of this page is available: LABEL." with two buttons:

- **Update now** runs the page's save functions, then reloads the page. If a save fails, the page stays and says that the unsaved text could not be kept.
- **Not now** hides the notice until a different build is published.

The page never reloads on its own. It checks at most once a minute, and ignores a stamp it cannot fetch or read, such as a 404, a network error or a file that is not a stamp: no notice, no message and no retry. The label is shown as text, and a label with characters a stamp cannot hold is ignored.

A page keeps unsent text, such as a message being written, by registering a save function:

```js
import { openSite, keepDraft } from "./shared/sitesync.js";

const site = await openSite();
const draft = keepDraft(document.getElementById("composer-text"), "my-site:draft");
site.saveBeforeUpdate(() => draft.save());
// After the text is sent: draft.clear();
```

`keepDraft` keeps the field's text in the tab's `sessionStorage` and puts it back into the empty field after the reload. The chat demo does this for its composer.

The Claude artifact and ChatGPT Site copies show no notice and fetch nothing. Whether a page on either host can fetch a file from its own build has not been checked against a live copy; until that check passes, the notice stays off there. A page served with a host tag other than `static`, or a page without its stamp tags, is also left alone.

`mise run browser:update`, part of `mise run ci`, checks the notice in headless Chrome: it stamps two builds of the chat demo, opens the older one, serves the newer one, and checks the notice, a draft kept across the update, and a refused save that keeps the page.

## Publish a selected section

Set `SITE` to the absolute path of a directory with your `sitesync.json`. For a copy named `pages`, hand sitesync the generated files in `$SITE/dist/pages/`. Start with an empty output directory for each build so that files from a previous selection cannot be published again.

### Logseq and logseq-gardener

In a graph that uses triple-lowbar file names, `--include Field Notes` selects `Field Notes` and its child pages. Use `--filename-format legacy` for a graph with legacy file names. The generator applies the graph's publishing settings and each page's `public::` property. See [Publish part of a garden](https://github.com/codekiln/logseq-gardener#publish-part-of-a-garden-as-a-website).

```sh
lsg publish --graph ~/notes --filename-format triple-lowbar \
  --include "Field Notes" --output "$SITE/dist/pages"
```

### Quartz

From your Quartz project, prepare a content directory with the selected notes, an `index.md` entry page, and their assets. Quartz can also filter Markdown using `ExplicitPublish` and `publish: true`. Its Markdown filter still emits other files, including attachments. Keep the input directory limited to files intended for the section, or exclude other files with `ignorePatterns`. See [Private Pages](https://quartz.jzhao.xyz/features/private-pages).

```sh
npx quartz build --directory ./selected-content --output "$SITE/dist/pages"
```

### Check the copy that readers will open

1. Inspect the generated directory for the section's entry page, its linked notes and their assets. Run `sitesync check "$SITE" --adapters "$ADAPTERS"`, where `ADAPTERS` is the path to your adapters file.
2. Run `sitesync plan "$SITE" --copy pages --adapters "$ADAPTERS"`, then apply the plan with the same adapters file. Open the deployed URL, follow links in both directions and try the sketch. Use relative paths under the project's Pages prefix.
3. For a ChatGPT Site, check the same links and assets on its deployed URL. For Claude, prepare the exact-path build described below and check the same routes inside the artifact. The [host test in #123](https://github.com/codekiln/sitesync/issues/123) found that `notes/example` returned 404 on Claude while `notes/example.html` opened.
4. Edit the Markdown at its source, rebuild and publish. Check that the note changed and repeat the interaction. Review reader corrections in Git before applying them to the source notes.

The [footbridge sketch](https://codekiln.github.io/sitesync/garden/notes/lantern.html) uses the home copy. Run `mise run site:build --site site` from this repository. The example generator reads `examples/garden/` and writes the note, its companion, the script and its asset under `site/dist/pages/garden/notes/`. The Pages workflow publishes the home copy with sitesync.

## What sitesync checks

An adapter's `describe` answer may report what its host can serve. sitesync checks each copy's build against what that copy's adapter reports:

- the number of files in the build, against `limits.files`;
- the size of each file, against `limits.file_bytes`;
- the size of the whole build, against `limits.bytes`;
- each file's type, its extension, against `limits.types`;
- on a host that reports `"paths":"exact"`, every link in the build's HTML.

The link check reads the `href` and `src` values of each `.html` file. It resolves each address against the file's folder, without its query or fragment, and reports one that names no file in the build. An address that ends in `/` must name a folder that holds `index.html`. The check also reports a root-relative address, such as `/notes/a.html`, and one that climbs above the build. It skips an address with a scheme, such as `https:`, one that starts with `//`, and one that is only a fragment. The check reads only the build's files and fetches nothing.

The Claude artifact adapter reports file count, size, type and exact-path limits. The ChatGPT Sites adapter reports a copy size limit of 1 GiB, which matches the core limit. The GitHub Pages adapter adds no checks for static build limits. The core also checks its file count limit of 100,000 for every copy.

## How each host finds a path

A generator usually writes a link to the page `notes/b.html` as `notes/b`. GitHub Pages and a ChatGPT Site serve `notes/b.html` for it. A Claude artifact serves a file only at its own path:

| Request | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| `a/b` where `a/b.html` exists | 404 | serves `a/b.html` | serves `a/b.html` |
| `a/b.html` | serves it | redirects to `a/b`, then serves it | serves it |
| `a/b` where `a/b/index.html` exists | redirects to `a/b/` | serves `a/b/index.html` | redirects to `a/b/` |
| `/a/b.html`, root-relative | a wrong address: the artifact serves the build below a path of its own, `/_f/<version>/` | serves it | serves it on a user site; a project site is served below `/<repository>/` |

A redirect from `a/b` to `a/b/` breaks a page whose links are relative, because the browser then resolves them from inside `a/b/`. So on a Claude artifact a link to a folder ends in `/`, and a link to a page names its `.html` file.

These results were observed on 2026-12-17 with a test artifact, a test ChatGPT Site and a public Pages site.

## A post-build step for a Claude artifact

The step runs after the generator, in the site's repository, and writes `dist/claude/`. It depends on the generator: which attributes hold links, which scripts make links in the browser, and what the search index holds. For a Quartz garden, a step that did the following made every link on a test artifact open its page, including the explorer, links in the text, breadcrumbs, backlinks and the home link:

- Rewrite each internal `href` and `src` to name a real file: `x` becomes `x.html`, and a folder `x` becomes `x/`.
- Load one small script first on every page. It finds the copy's real root from the page's own address, and corrects the links the generator's scripts make in the browser before they are followed or fetched, including root-relative ones. Quartz's explorer, search and graph make their links in the browser from `static/contentIndex.json`, so rewriting the HTML alone leaves those links broken.
- Leave out the preview images. Quartz writes one Open Graph image for each page, used only when another site shows a preview of a link. A reader inside an artifact never sees them, and in the test garden they were 650 of 1,584 files. Turn them off for the Claude build (`@quartz-community/og-image` with `enabled: false`) or delete them in the step.
- Drop files whose type the host doesn't serve, such as `.vtt` subtitles, or rename a file the page reads as text so its name ends in `.txt`, as [the demos do](#how-the-demos-fit-each-host). The Claude adapter lists the types it reports in `SERVED_TYPES` in `crates/sitesync-claude/src/artifact.rs`.

A build made this way also works on a ChatGPT Site and on Pages, because both serve `x.html` when a link names it. Quartz has no setting that writes links with `.html`; its own path functions remove the extension.

## Split a large site into sections

A Claude artifact holds at most 511 files. The test garden still held 921 files after the step above, so it became one artifact for each section a reader needs on Claude:

1. Make each section its own sitesync site, with its own `sitesync.json` and a Claude copy.
2. Have the post-build step's section mode copy only that section's pages and the files every page shares, such as the generator's CSS, scripts and fonts.
3. Filter the search index to the section's pages.
4. Point each link to another section at the Pages copy, which holds the whole site.
5. Make the build's `index.html` open the section.

In the test, one section of 17 pages built to 89 files: 50 shared files and 39 of the section's own. That leaves room for about 460 more files of the section's own before the artifact is full.

A link to the Pages copy opens only for a reader who can read the Pages site. On a Pages site published privately, a reader without access to the repository sees a GitHub sign-in page.

## A page with scripts, images and sounds

The [canal lock demo](https://codekiln.github.io/sitesync/piece/), in `site/piece/`, is one page that loads three script modules, a stylesheet, a PNG image and two WAV sounds. Each copy carries every one of them, so the demo needs no fallback:

| The piece's files | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| `.js` modules, `.css` | served | served | served |
| `.png` image | served | served | served |
| `.wav` sounds | served | served | served |
| A `.vtt` caption file, which the piece doesn't use | refused | served | served |

The Claude column is `SERVED_TYPES` in `crates/sitesync-claude/src/artifact.rs`; the artifact host refused `.vtt` on 2026-12-17. A static ChatGPT Site and GitHub Pages serve any file. A ChatGPT Site that runs a Worker, one whose site has `worker/ai.js`, serves its pages from `.mise/lib/chatgpt-worker.mjs`, which sends a file whose type is not in its `TYPES` list as `application/octet-stream`.

An exact-path host also refuses a link that climbs out of the build. The piece links to the home page by its full Pages address, because a Claude artifact or a ChatGPT Site holds no page above the demo.

`mise run browser:piece`, part of `mise run ci`, checks the demo on this machine:

1. It builds the Pages, Claude and ChatGPT copies with `site:build`, and checks that each build holds the piece's files exactly as committed.
2. It runs `sitesync check site/piece --adapters` with the three adapters, which answer only `describe`, so each build is checked against the limits its adapter reports.
3. It serves each build on localhost the way [How each host finds a path](#how-each-host-finds-a-path) describes, and for the Claude copy puts `index.html` inside the artifact host's page skeleton, the newest in `WRAPPERS` in `crates/sitesync-claude/src/host.rs`.
4. It plays the piece to its end in headless Chrome from each build, and fails when a file does not load, the image or a sound does not decode, or the page reports an error.

`mise run site:piece-assets` writes the image and sounds from code in `.mise/lib/piece-assets.mjs`, and `mise run ci` fails when a committed file differs from what it writes. The check runs no real host; [Make your own copy](make-your-own-copy.md) publishes the demos to your own accounts.

## How the demos fit each host

The other demos link to the home page with `../` and read text files the artifact host does not serve: each rows file, `data/<collection>.jsonl`, and each `ai` feature's instructions, `ai/<feature>.md`. The page fetches both on every copy, because each copy shows the rows git holds, so the build keeps them. `site:build` changes three things for the copies that need it:

| What `site:build` writes | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| The home link `../` | the Pages home | the Pages home | `../`, as committed |
| `data/*.jsonl` and `ai/*.md` | the same name plus `.txt`, such as `data/tips.jsonl.txt` | as committed | as committed |
| `<meta name="sitesync-text-suffix" content=".txt">` | in every page | none | none |

The Pages home comes from the page's `sitesync-forms` tag: `https://github.com/OWNER/REPO/issues/new`, which `--forms` sets, gives `https://OWNER.github.io/REPO/`. A Pages site on a custom domain needs its own link.

`site/shared/sitesync.js` adds `.txt` to the rows and instructions files it fetches when the page holds the `sitesync-text-suffix` tag, and ignores any other value of the tag. A site of your own that uses the module can make its Claude build the same way.

`mise run site:fit`, part of `mise run ci`, builds every demo's copies and runs `sitesync check --adapters` on them with the three adapters, which answer only `describe`.

## What each host takes

| Limit | Claude artifact | ChatGPT Site | GitHub Pages |
| --- | --- | --- | --- |
| Files | 511 in a version; 255 in one publish call | none published | none published |
| One file | 23 MB | none published | 100 MiB, the largest file github.com accepts in a push |
| Whole copy | 256 MB in a version; 64 MB in one publish call | none published | 1 GB published site |
| File types | a fixed list of web types | any | any |
| Paths | exact | `x` finds `x.html` and `x/index.html` | `x` finds `x.html`; `x/index.html` through a redirect to `x/` |

The Claude adapter publishes a build of more than 255 files or 64 MB in several calls to the same artifact, and writes the copy's record only after a read shows the whole build. sitesync itself takes a build of at most 1 GiB and 100,000 files on any host.

Sources:

- Claude artifact: the description of Claude Code's built-in `Artifact` tool, read on 2026-12-17. The limit for one file read 15 MB for binary files and 16 MB for text earlier the same day, so the values can change without notice. The Claude adapter keeps them in `crates/sitesync-claude/src/artifact.rs`.
- ChatGPT Site: OpenAI's [Creating and using ChatGPT Sites](https://help.openai.com/en/articles/20001339) states no limit on files or size. Sites run on Cloudflare Workers, whose [limits](https://developers.cloudflare.com/workers/platform/limits/) allow 20,000 static files in a version and 25 MiB in one file, but OpenAI doesn't say those limits apply to a Site.
- GitHub Pages: [GitHub Pages limits](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits) and [About large files on GitHub](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github). A Pages deploy must also finish within 10 minutes.
