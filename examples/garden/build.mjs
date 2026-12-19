// A small upstream build for the example's two Markdown notes.
import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";

const output = process.argv[2];
if (!output) throw new Error("Usage: node examples/garden/build.mjs OUTPUT_DIR");

function escapeHtml(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

// The example uses a title, plain paragraphs and links to its two pages.
function paragraph(text) {
  return escapeHtml(text)
    .replace(/\[([^\]]+)\]\(([a-z-]+\.html)\)/g, '<a href="$2">$1</a>')
    .replaceAll("\n", " ");
}

const sketch = `    <section class="sketch" aria-labelledby="sketch-title">
      <h2 id="sketch-title">Try the lantern</h2>
      <div class="bridge" data-bridge aria-hidden="true"></div>
      <p data-description role="status">The footbridge is dark.</p>
      <button type="button" aria-pressed="false" hidden>Toggle lantern</button>
      <noscript><p>The sketch uses JavaScript to light the lantern.</p></noscript>
    </section>
    <script type="module" src="sketch.js"></script>`;

await mkdir(join(output, "assets"), { recursive: true });
for (const file of ["notes.css", "sketch.js", "assets/lantern.json"]) {
  await copyFile(new URL(file, import.meta.url), join(output, file));
}

for (const name of ["lantern", "materials"]) {
  const markdown = await readFile(new URL(name + ".md", import.meta.url), "utf8");
  const [heading, ...body] = markdown.trim().split(/\r?\n\r?\n/);
  const title = escapeHtml(heading.slice(2));
  const paragraphs = body.map((text) => "    <p>" + paragraph(text) + "</p>").join("\n");
  await writeFile(join(output, name + ".html"), `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${title}</title>
  <link rel="stylesheet" href="notes.css">
</head>
<body>
  <main>
    <article>
      <h1>${title}</h1>
${paragraphs}
    </article>
${name === "lantern" ? sketch : ""}
  </main>
</body>
</html>
`);
}
