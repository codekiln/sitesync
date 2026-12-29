// Write the Worker of a ChatGPT Site's build: one ES module that serves the
// built pages and the site's `ai` route. site:build calls it for a chatgpt
// copy of a site that holds worker/ai.js:
//
//   node .mise/lib/chatgpt-worker.mjs --site DIR --pages DIR --copy NAME --out FILE
//
// --site is the site folder, --pages the finished build of its pages, --copy
// the copy's name in the manifest, and --out the module to write.
//
// The Sites plugin takes a server-backed Site as a Cloudflare Worker ES
// module at dist/server/index.js that default-exports `fetch`, and its
// Worker starter keeps every file inside that module rather than beside it.
// So this module holds each page file, the browser module's untrustedBlock,
// the reference route from worker/ai.js, and the route's build:
//
// - only the `ai` features whose entry on this copy is `use`, so a `link`
//   or `none` entry answers 404 and never spends money;
// - each feature's instructions, from ai/<feature>.md in the built pages;
// - the model, output limit and spend limits, from worker/ai.json, which
//   the site's owner writes, since they decide what each call costs; and
// - the newest readers' tips, from the rows the build ships, when
//   worker/ai.json names a tips collection.
//
// It reads no key and writes none: the route reads OPENAI_API_KEY from the
// Site's own environment when it runs.
import { lstatSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

function fail(problem) {
  console.error(`chatgpt-worker: ${problem}`);
  process.exit(1);
}

function args() {
  const o = {};
  const a = process.argv.slice(2);
  for (let i = 0; i < a.length; i += 2) {
    const k = a[i];
    if (!["--site", "--pages", "--copy", "--out"].includes(k) || a[i + 1] === undefined) {
      fail(`usage: chatgpt-worker.mjs --site DIR --pages DIR --copy NAME --out FILE (got ${k})`);
    }
    o[k.slice(2)] = a[i + 1];
  }
  for (const k of ["site", "pages", "copy", "out"]) if (!o[k]) fail(`--${k} is required`);
  return o;
}

const opts = args();
const readJson = (path) => {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (e) {
    fail(`${path}: ${e.message}`);
  }
};

// Every file of the built pages, by the path a reader asks for.
const TYPES = {
  html: "text/html; charset=utf-8",
  js: "text/javascript; charset=utf-8",
  mjs: "text/javascript; charset=utf-8",
  css: "text/css; charset=utf-8",
  json: "application/json",
  jsonl: "application/x-ndjson",
  md: "text/markdown; charset=utf-8",
  webmanifest: "application/manifest+json",
  svg: "image/svg+xml",
  png: "image/png",
  jpg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  pdf: "application/pdf",
  mp3: "audio/mpeg",
  mp4: "video/mp4",
  wav: "audio/wav",
  txt: "text/plain; charset=utf-8",
};
const files = {};
function walk(dir, prefix) {
  for (const name of readdirSync(dir).sort()) {
    const path = join(dir, name);
    const st = lstatSync(path);
    const rel = `${prefix}/${name}`;
    if (st.isSymbolicLink()) fail(`${path} is a symbolic link`);
    if (st.isDirectory()) walk(path, rel);
    else if (st.isFile()) {
      const ext = name.includes(".") ? name.split(".").pop().toLowerCase() : "";
      files[rel] = [TYPES[ext] || "application/octet-stream", readFileSync(path).toString("base64")];
    } else fail(`${path} is not a regular file`);
  }
}
walk(opts.pages, "");
if (!files["/index.html"]) fail(`${opts.pages} holds no index.html`);

// The route's build: only the ai features this copy uses.
const manifest = readJson(join(opts.site, "sitesync.json"));
const used = Object.entries(manifest.features || {})
  .filter(([, f]) => f && f.needs === "ai" && f.on && f.on[opts.copy] === "use")
  .map(([name]) => name)
  .sort();
const settingsPath = join(opts.site, "worker/ai.json");
const settings = used.length ? readJson(settingsPath) : {};
const positive = (v) => Number.isInteger(v) && v > 0;
const features = {};
for (const name of used) {
  const s = settings[name];
  if (!s || typeof s !== "object") fail(`${settingsPath} has no entry for the ai feature ${name}, which the ${opts.copy} copy uses`);
  if (typeof s.model !== "string" || !s.model) fail(`${settingsPath}: ${name}.model must name a model`);
  for (const k of ["maxOutputTokens", "hourlyPerReader", "dailyPerFeature"]) {
    if (!positive(s[k])) fail(`${settingsPath}: ${name}.${k} must be a whole number above 0`);
  }
  let instructions;
  try {
    instructions = readFileSync(join(opts.pages, "ai", `${name}.md`), "utf8");
  } catch {
    fail(`the build holds no ai/${name}.md, the instructions of the ai feature ${name}`);
  }
  const f = {
    instructions,
    model: s.model,
    maxOutputTokens: s.maxOutputTokens,
    hourlyPerReader: s.hourlyPerReader,
    dailyPerFeature: s.dailyPerFeature,
    tips: [],
  };
  if (s.tips !== undefined) {
    const t = s.tips;
    if (!t || typeof t.collection !== "string" || !/^[a-z0-9][a-z0-9_-]{0,63}$/.test(t.collection)) {
      fail(`${settingsPath}: ${name}.tips.collection must name a collection`);
    }
    const field = t.field ?? "text";
    const newest = t.newest ?? 3;
    const max = t.max ?? 280;
    if (typeof field !== "string" || !positive(newest) || !positive(max)) {
      fail(`${settingsPath}: ${name}.tips needs a field name and whole numbers above 0 for newest and max`);
    }
    let text = "";
    try {
      text = readFileSync(join(opts.pages, "data", `${t.collection}.jsonl`), "utf8");
    } catch {
      // A collection with no rows yet gives no tips.
    }
    const rows = text
      .split("\n")
      .filter((l) => l.trim() !== "")
      .map((l) => JSON.parse(l));
    // The order the page uses: oldest first by time, then id; newest first after reverse.
    rows.sort((a, b) => (a.created_at || "").localeCompare(b.created_at || "") || String(a.id).localeCompare(String(b.id)));
    f.tips = rows
      .reverse()
      .slice(0, newest)
      .map((r) => ({ text: String(r[field] ?? "") }));
    f.tipChars = max;
  }
  features[name] = f;
}

// The two modules, made into functions of one file. Each `export` is
// dropped and the route's one import is replaced by the helper it names.
// A source this cannot take apart stops the build.
function inline(path, { drop = [] } = {}) {
  let src = readFileSync(path, "utf8");
  for (const line of drop) {
    const n = src.split(line).length - 1;
    if (n !== 1) fail(`${path}: ${JSON.stringify(line)} occurs ${n} times, not once`);
    src = src.replace(line, "");
  }
  src = src.replace(/^export (?=(?:async )?function |const |class )/gm, "");
  const left = /^\s*(?:export|import)\b.*$/m.exec(src);
  if (left) fail(`${path}: cannot inline the line ${JSON.stringify(left[0])}`);
  return src;
}
const shared = inline(join(opts.pages, "shared/sitesync.js"));
const route = inline(join(opts.site, "worker/ai.js"), {
  drop: ['import { untrustedBlock } from "../../shared/sitesync.js";'],
});

const out = `// Generated by site:build for the ${opts.copy} copy of ${manifest.site}. Do not edit:
// change worker/ai.js, worker/ai.json, ai/ or the pages, and build again.

const FILES = ${JSON.stringify(files)};

const BUILD = ${JSON.stringify({ features })};

const { untrustedBlock } = (() => {
${shared}
return { untrustedBlock };
})();

const { makeAiRoute } = (() => {
${route}
return { makeAiRoute };
})();

const ai = makeAiRoute(BUILD);

function decode(b64) {
  const s = atob(b64);
  const bytes = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) bytes[i] = s.charCodeAt(i);
  return bytes;
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname.startsWith("/sitesync/ai/")) return ai(request, env);
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method not allowed", { status: 405, headers: { allow: "GET, HEAD" } });
    }
    let path = url.pathname;
    if (path.endsWith("/")) path += "index.html";
    const file = Object.hasOwn(FILES, path) ? FILES[path] : null;
    if (!file) return new Response("Not found", { status: 404, headers: { "content-type": "text/plain; charset=utf-8" } });
    return new Response(request.method === "HEAD" ? null : decode(file[1]), {
      headers: { "content-type": file[0], "cache-control": "no-cache" },
    });
  },
};
`;
writeFileSync(opts.out, out);

// The check the Sites plugin's Worker starter makes: the module loads as
// ESM and default-exports fetch.
const mod = await import(`data:text/javascript;base64,${Buffer.from(out).toString("base64")}`);
if (typeof mod.default?.fetch !== "function") fail(`${opts.out} does not default-export fetch`);
