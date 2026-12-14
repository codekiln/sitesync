# Make your own copy

Each demo under `site/` is a self-contained sitesync site: `index.html`, its script, `sitesync.json` and `data/`, plus the shared files in `site/shared/`. You can publish the demos under your own accounts.

## On your own GitHub Pages

This works fully today.

1. Fork the repository on GitHub.

2. In your fork's settings, under **Pages**, set the source to **GitHub Actions**.

3. In each demo's `index.html`, change the `sitesync-forms` tag to your fork's issue form address, so form fallbacks send rows to your fork:

   ```html
   <meta name="sitesync-forms" content="https://github.com/YOUR-NAME/sitesync/issues/new">
   ```

4. Push to `main`. The Pages workflow checks every demo and deploys `site/`.

## On a Claude artifact or a ChatGPT Site

You can publish a demo's files to either host today, but the copy cannot store rows yet. The browser module reads rows from the demo's `data/` files; storing a reader's row in a Claude artifact's database or a ChatGPT Site's database is part of the Claude artifact adapter ([#5](https://github.com/codekiln/sitesync/issues/5)) and the ChatGPT Sites adapter ([#6](https://github.com/codekiln/sitesync/issues/6)).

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
