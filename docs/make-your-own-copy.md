# Make your own copy

Each demo under `site/` is a self-contained sitesync site: `index.html`, its script, `sitesync.json` and `data/`, plus the shared files in `site/shared/`. You can publish the demos under your own accounts.

## Publish your copy to GitHub Pages

This works fully today. The repository's Pages workflow builds each demo and publishes it with `sitesync plan` and `sitesync apply`, through the GitHub Pages adapter.

1. Fork the repository on GitHub, and enable Actions in your fork.

2. In each demo's `index.html`, change the `sitesync-forms` tag to your fork's issue form address, so form fallbacks send rows to your fork:

   ```html
   <meta name="sitesync-forms" content="https://github.com/YOUR-NAME/sitesync/issues/new">
   ```

3. Create the labels the issue forms apply, so `pull` can find each form's issues:

   ```sh
   for l in site:chat site:docs site:game collection:messages collection:comments collection:edits collection:tips; do
     gh label create "$l" --repo YOUR-NAME/sitesync
   done
   ```

4. Push to `main`. The Pages workflow checks every demo, pushes each one's build to the `gh-pages` branch, and commits each copy's record in `records/` back to `main`.

5. In your fork's settings, under **Pages**, choose **Deploy from a branch**, then `gh-pages` and `/ (root)`. If your fork's `github-pages` environment limits which branches may deploy, add `gh-pages`.

To publish from your own machine instead, set up the adapter as [Set up the GitHub Pages adapter](adapters.md#set-up-the-github-pages-adapter) describes, run `mise run site:build`, and plan and apply each demo with `--copy pages`.

To bring readers' rows into your copy, run `sitesync pull site/docs --from pages` on a branch, then open a pull request with the changed `data/` files.

## On a Claude artifact or a ChatGPT Site

Both hosts have adapters: [Set up the Claude artifact adapter](adapters.md#set-up-the-claude-artifact-adapter) and [Set up the ChatGPT Sites adapter](adapters.md#set-up-the-chatgpt-sites-adapter) describe how `plan`, `apply` and `pull` reach each one through an AI agent's session. The demos' pages cannot store rows on either host yet: the browser module reads rows from the demo's `data/` files. A ChatGPT Site whose Worker writes the rows table in [The rows table](adapters.md#the-rows-table) can store rows, and `sitesync pull --from chatgpt` brings them into git.

To publish a read-only copy now:

1. Copy the demo's folder and `site/shared/` so that the demo's `../shared/` paths still resolve, or inline the shared files into the page if the host takes a single file.

2. Set the `sitesync-copy` tag to the copy's name in the manifest, so the page shows that copy's access:

   ```html
   <meta name="sitesync-copy" content="claude">
   ```

3. Publish the files with the host's own tools, such as an AI engine session that can publish artifacts or Sites.

## Linking your copies

When a collection's access on one copy is a `link` to another copy, the page shows a button to that copy if it knows the address. Add one tag per published copy to each copy's page:

```html
<meta name="sitesync-copy-address" content="chatgpt https://your-site.example">
```

Only `https://` addresses are used.
