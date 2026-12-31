// Check that a stamped build shows its version on every page:
//   node .mise/lib/stamped-pages.mjs BUILD...
// For each build, every page that names its host (each sitesync page) must
// carry one sitesync-label, sitesync-commit and sitesync-changelog tag; the
// changelog tag must resolve, from that page's folder, to the build's
// sitesync-changelog.html; a page at the build's top must load
// site/shared/sitesync.js, which shows the line; and the changelog page
// must hold no script and load nothing. A ChatGPT Worker build keeps its pages inside
// dist/server/index.js; their embedded copies are checked the same way.
// Prints each problem and exits 1 when there is one. site:build-test runs it.
import { existsSync, readdirSync, readFileSync, lstatSync } from "node:fs";
import { join, posix } from "node:path";

const problems = [];

/** Every file of a build, by its path from the build's top, as text. */
function filesOf(build) {
  const worker = join(build, "dist/server/index.js");
  if (existsSync(worker)) {
    const src = readFileSync(worker, "utf8");
    const m = /^const FILES = (\{.*\});$/m.exec(src);
    if (!m) throw new Error(`${worker}: no FILES table`);
    const out = {};
    for (const [p, [, b64]] of Object.entries(JSON.parse(m[1]))) out[p.slice(1)] = Buffer.from(b64, "base64").toString("utf8");
    return out;
  }
  const top = existsSync(join(build, "dist")) ? join(build, "dist") : build;
  const out = {};
  const walk = (dir, prefix) => {
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      const rel = prefix ? `${prefix}/${name}` : name;
      if (lstatSync(path).isDirectory()) walk(path, rel);
      else if (/\.(html|js|mjs)$/.test(name)) out[rel] = readFileSync(path, "utf8");
    }
  };
  walk(top, "");
  return out;
}

const metas = (html, name) => [...html.matchAll(new RegExp(`<meta name="${name}" content="([^"]*)">`, "g"))].map((m) => m[1]);

for (const build of process.argv.slice(2)) {
  const files = filesOf(build);
  const say = (msg) => problems.push(`${build}: ${msg}`);
  const changelog = files["sitesync-changelog.html"];
  if (changelog === undefined) say("no sitesync-changelog.html");
  else {
    const lower = changelog.toLowerCase();
    if (lower.includes("<script")) say("sitesync-changelog.html holds a script");
    if (/\s(src|srcset)=/.test(lower)) say("sitesync-changelog.html loads a file");
    if (!lower.includes("default-src 'none'")) say("sitesync-changelog.html has no Content-Security-Policy");
  }
  let pages = 0;
  for (const [rel, html] of Object.entries(files)) {
    if (!rel.endsWith(".html") || rel === "sitesync-changelog.html") continue;
    if (metas(html, "sitesync-host").length === 0) continue;
    pages++;
    for (const name of ["sitesync-label", "sitesync-commit", "sitesync-changelog"]) {
      const n = metas(html, name).length;
      if (n !== 1) say(`${rel} holds ${n} ${name} tags`);
    }
    const [link] = metas(html, "sitesync-changelog");
    if (link !== undefined && posix.normalize(posix.join(posix.dirname(rel), link)) !== "sitesync-changelog.html") {
      say(`${rel}: its changelog tag ${JSON.stringify(link)} does not resolve to the build's sitesync-changelog.html`);
    }
    // A page at the build's top shows the line when it, or a script it
    // loads, imports the browser module. A page further down carries the
    // tags, but site:build refuses a ../ import, so it loads no module.
    const dir = posix.dirname(rel);
    if (dir !== ".") continue;
    const scripts = [...html.matchAll(/<script[^>]*\ssrc="([^"]+)"/g)].map((m) => files[posix.normalize(posix.join(dir, m[1]))] || "");
    if (![html, ...scripts].some((t) => /shared\/sitesync\.js/.test(t))) say(`${rel} does not load shared/sitesync.js, so it shows no build line`);
  }
  if (pages === 0) say("holds no page that names its host");
}

for (const p of problems) console.error(`stamped-pages: ${p}`);
process.exit(problems.length ? 1 : 0);
