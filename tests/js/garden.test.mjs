import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { appendFile, cp, mkdtemp, readFile, readdir, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const build = fileURLToPath(new URL("../../.mise/tasks/site/build", import.meta.url));
const notePath = "garden/notes/lantern.html";
const siteUrl = new URL("https://example.test/project/");

function follow(page, attribute, target) {
  assert.ok(page.html.includes(attribute + '="' + target + '"'), target);
  const url = new URL(target, page.url);
  assert.ok(url.href.startsWith(siteUrl.href), url.href);
  return { url, path: url.href.slice(siteUrl.href.length) };
}

async function checkBuild(t, output, expectedText) {
  const text = (path) => readFile(join(output, path), "utf8");
  const home = { html: await text("index.html"), url: siteUrl };
  const note = follow(home, "href", notePath);
  note.html = await text(note.path);
  assert.ok(note.html.includes(expectedText));

  const companion = follow(note, "href", "materials.html");
  companion.html = await text(companion.path);
  assert.ok(companion.html.includes("What the lantern reveals"));
  assert.equal(follow(companion, "href", "lantern.html").path, note.path);
  const stylesheet = follow(note, "href", "notes.css");
  const script = follow(note, "src", "sketch.js");

  const attrs = new Map([["aria-pressed", "false"]]);
  const button = Object.assign(new EventTarget(), {
    hidden: true,
    getAttribute: attrs.get.bind(attrs),
    setAttribute: attrs.set.bind(attrs),
  });
  const bridge = { classList: { toggle: (name, on) => lit.set(name, on) } };
  const lit = new Map();
  const description = { textContent: "" };
  const elements = { button, "[data-bridge]": bridge, "[data-description]": description };
  Object.defineProperty(globalThis, "document", {
    configurable: true,
    value: { querySelector: (selector) => elements[selector] },
  });

  const assetPath = join(output, "garden/notes/assets/lantern.json");
  const asset = await readFile(assetPath, "utf8");
  const fetch = t.mock.method(globalThis, "fetch", async (url) => {
    assert.equal(url.href, pathToFileURL(assetPath).href);
    return new Response(asset);
  });

  try {
    await import(pathToFileURL(join(output, script.path)).href);
    assert.equal(fetch.mock.callCount(), 1);
    assert.equal(button.hidden, false);
    button.dispatchEvent(new Event("click"));
    assert.equal(attrs.get("aria-pressed"), "true");
    assert.equal(lit.get("lit"), true);
    assert.equal(description.textContent, JSON.parse(asset).lit);
    button.dispatchEvent(new Event("click"));
    assert.equal(attrs.get("aria-pressed"), "false");
    assert.equal(lit.get("lit"), false);
    assert.equal(description.textContent, JSON.parse(asset).dark);
  } finally {
    fetch.mock.restore();
    delete globalThis.document;
  }

  assert.deepEqual((await readdir(join(output, "garden/notes"))).sort(),
    ["assets", "lantern.html", "materials.html", "notes.css", "sketch.js"]);
  return [companion.html, await text(stylesheet.path), await text(script.path), asset];
}

test("the home build keeps the sketch and relative links after a Markdown edit", async (t) => {
  // On macOS the temp folder is a symbolic link; the sketch resolves the real path.
  const fixture = await realpath(await mkdtemp(join(tmpdir(), "sitesync-garden-")));
  t.after(() => rm(fixture, { recursive: true, force: true }));
  for (const path of ["site/index.html", "site/sitesync.json", "site/shared", "examples/garden"]) {
    await cp(path, join(fixture, path), { recursive: true });
  }

  const first = join(fixture, "first");
  execFileSync(build, ["--site", "site", "--out", first], { cwd: fixture });
  const original = await checkBuild(t, join(first, "pages"), "At dusk the footbridge disappears");

  await appendFile(join(fixture, "examples/garden/lantern.md"), "\nA bell now marks the far bank.\n");
  const second = join(fixture, "second");
  execFileSync(build, ["--site", "site", "--out", second], { cwd: fixture });
  const rebuilt = await checkBuild(t, join(second, "pages"), "A bell now marks the far bank.");
  assert.deepEqual(rebuilt, original);
});
