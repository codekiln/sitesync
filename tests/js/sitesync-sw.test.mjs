// The app shell service worker, site/shared/sitesync-sw.js, run in a Node
// vm with stand-ins for Cache Storage, fetch and the worker's clients. Each
// test name says what a host or a build tries and what must happen. The
// browser cases in tests/browser/local.mjs run the same worker in Chrome.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { openShell } from "../../site/shared/sitesync.js";

const SOURCE = readFileSync(new URL("../../site/shared/sitesync-sw.js", import.meta.url), "utf8");
const SCOPE = "https://fake.example/demo/";

/** A same-origin answer, as fetch gives a page: Node's own Response says "default". */
class Basic extends Response {
  get type() {
    return "basic";
  }
}

/** Cache Storage, in memory. */
function cacheStorage() {
  const all = new Map();
  const cache = (m) => ({
    async put(key, r) {
      m.set(typeof key === "string" ? new URL(key, SCOPE).href : key.url, await r.clone().text());
    },
    async match(key) {
      const body = m.get(typeof key === "string" ? new URL(key, SCOPE).href : key.url);
      return body === undefined ? undefined : new Response(body);
    },
    async keys() {
      return [...m.keys()].map((url) => ({ url }));
    },
  });
  return {
    all,
    async open(name) {
      if (!all.has(name)) all.set(name, new Map());
      return cache(all.get(name));
    },
    async has(name) {
      return all.has(name);
    },
    async delete(name) {
      return all.delete(name);
    },
    async keys() {
      return [...all.keys()];
    },
  };
}

/**
 * Start the worker for `site` against a host that serves `files`, a map from
 * a path under SCOPE to its body. `files` may be changed between steps.
 */
function worker({ site = "demo", files, caches = cacheStorage(), clients = [] } = {}) {
  const listeners = {};
  const fetched = [];
  const self = {
    location: { href: `${SCOPE}sitesync-sw.js?site=${encodeURIComponent(site)}` },
    registration: { scope: SCOPE },
    clients: { matchAll: async () => clients, claim: async () => {} },
    addEventListener: (type, f) => (listeners[type] = f),
  };
  const fetch = async (href) => {
    const url = typeof href === "string" ? href : href.url;
    fetched.push(url);
    const path = url.startsWith(SCOPE) ? url.slice(SCOPE.length) : null;
    const body = path === null ? undefined : typeof files[path] === "function" ? files[path]() : files[path];
    const r = body === undefined ? new Basic("", { status: 404 }) : new Basic(body, { status: 200 });
    Object.defineProperty(r, "url", { value: url });
    return r;
  };
  vm.runInNewContext(SOURCE, { self, caches, fetch, Response, URL, Map, Set, Promise, Error, JSON, String, Array });
  const run = (type, extra) => {
    const waits = [];
    let answer;
    const event = { waitUntil: (p) => waits.push(p), respondWith: (p) => (answer = p), ...extra };
    listeners[type](event);
    // A worker may call waitUntil later, while its answer is pending, so
    // wait for the answer first and then for every promise it added.
    const done = async () => {
      if (answer) await answer.catch(() => {});
      for (let i = 0; i < waits.length; i++) await waits[i].catch(() => {});
      return Promise.all(waits);
    };
    return {
      get done() {
        return done();
      },
      answered: () => answer,
    };
  };
  return { caches, fetched, run, install: () => run("install").done };
}

const build = (version, extra = {}) => ({
  "sitesync-build.json": JSON.stringify({ v: 1, site: "demo", version, label: version }),
  "sitesync-shell.json": JSON.stringify({ files: ["index.html", "app.js"] }),
  "index.html": `<p>${version}</p>`,
  "app.js": `// ${version}`,
  ...extra,
});

test("the worker caches every listed file of the build and names it current", async () => {
  const w = worker({ files: build("v1") });
  await w.install();
  const files = [...w.caches.all.get("sitesync:demo:v1").keys()].sort();
  assert.deepEqual(files, ["app.js", "index.html", "sitesync-build.json", "sitesync-shell.json"].map((f) => SCOPE + f));
  assert.equal(await (await (await w.caches.open("sitesync:demo:@current")).match("build")).text(), "v1");
});

for (const path of ["../other/index.html", "/index.html", "https://fake.example/other/x.js", "%2e%2e/x.js", "a/%2F/b", "a//b", "a\\b", "app.js?x=1", "./app.js"]) {
  test(`a shell list naming ${JSON.stringify(path)}, outside the site or not a plain path, is refused and no build is kept`, async () => {
    const files = build("v1", { "sitesync-shell.json": JSON.stringify({ files: ["index.html", path] }) });
    const w = worker({ files });
    await assert.rejects(w.install(), /is not a path inside the site/);
    assert.deepEqual([...w.caches.all.keys()], []);
    assert.ok(!w.fetched.some((u) => !u.startsWith(SCOPE)), `fetched off the site: ${w.fetched}`);
  });
}

test("a shell list that is not a list of files is refused", async () => {
  for (const body of ['{"files":"index.html"}', "[]", "null", JSON.stringify({ files: Array(2001).fill("a.js") })]) {
    const w = worker({ files: build("v1", { "sitesync-shell.json": body }) });
    await assert.rejects(w.install(), /sitesync-shell\.json/);
    assert.deepEqual([...w.caches.all.keys()], []);
  }
});

test("a stamp whose version carries markup is refused before any file is fetched", async () => {
  for (const version of ['v1"><script>', "", "a".repeat(81), "v1/../x", 7]) {
    const w = worker({ files: build("v1", { "sitesync-build.json": JSON.stringify({ version }) }) });
    await assert.rejects(w.install(), /no build version/);
    assert.deepEqual(w.fetched, [`${SCOPE}sitesync-build.json`]);
    assert.deepEqual([...w.caches.all.keys()], []);
  }
});

test("a worker started for a site name that could reach another site's caches refuses to start", () => {
  for (const site of ["../demo", "demo:v1", "Demo", ""]) {
    assert.throws(() => worker({ site, files: build("v1") }), /is not a site name/);
  }
});

test("a build the host replaces while it is being cached is never used", async () => {
  const files = build("v1");
  const w = worker({ files });
  await w.install();
  // The host publishes v2, then v3 while the worker is still caching v2.
  Object.assign(files, build("v2"));
  let asked = 0;
  files["sitesync-build.json"] = () => JSON.stringify({ version: ++asked === 1 ? "v2" : "v3" });
  const nav = w.run("fetch", { request: { method: "GET", mode: "navigate", url: SCOPE }, resultingClientId: "page-1" });
  assert.equal(await (await nav.answered()).text(), "<p>v1</p>");
  await nav.done;
  assert.ok(!w.caches.all.has("sitesync:demo:v2"), "the mixed build was kept");
  assert.equal(await (await (await w.caches.open("sitesync:demo:@current")).match("build")).text(), "v1");
});

test("a build with a listed file the host lacks is never used", async () => {
  const files = build("v1");
  const w = worker({ files });
  await w.install();
  Object.assign(files, build("v2", { "sitesync-shell.json": JSON.stringify({ files: ["index.html", "app.js", "missing.js"] }) }));
  const nav = w.run("fetch", { request: { method: "GET", mode: "navigate", url: SCOPE }, resultingClientId: "page-1" });
  await nav.done;
  assert.deepEqual([...w.caches.all.keys()].sort(), ["sitesync:demo:@current", "sitesync:demo:v1"]);
});

test("replacing a build removes this site's old caches and leaves every other site's alone", async () => {
  const caches = cacheStorage();
  for (const name of ["sitesync:demo-b:v1", "sitesync:demox:v1", "sitesync:demo:v0", "other"]) await caches.open(name);
  const w = worker({ files: build("v1"), caches });
  await w.install();
  await w.run("activate").done;
  assert.deepEqual([...caches.all.keys()].sort(), ["other", "sitesync:demo-b:v1", "sitesync:demo:@current", "sitesync:demo:v1", "sitesync:demox:v1"]);
});

test("an open page keeps its build after a newer one is cached", async () => {
  const files = build("v1");
  const clients = [{ id: "page-1" }];
  const w = worker({ files, clients });
  await w.install();
  const nav = w.run("fetch", { request: { method: "GET", mode: "navigate", url: SCOPE }, resultingClientId: "page-1" });
  await nav.done;
  Object.assign(files, build("v2"));
  await w.run("fetch", { request: { method: "GET", mode: "navigate", url: SCOPE }, resultingClientId: "page-2" }).done;
  assert.ok(w.caches.all.has("sitesync:demo:v2") && w.caches.all.has("sitesync:demo:v1"));
  const old = w.run("fetch", { request: { method: "GET", mode: "no-cors", url: `${SCOPE}app.js` }, clientId: "page-1" });
  assert.equal(await (await old.answered()).text(), "// v1");
  const fresh = w.run("fetch", { request: { method: "GET", mode: "no-cors", url: `${SCOPE}app.js` }, clientId: "page-3" });
  assert.equal(await (await fresh.answered()).text(), "// v2");
});

test("a request for a file the build does not list is left to the page's own network", async () => {
  const w = worker({ files: build("v1") });
  await w.install();
  for (const request of [
    { method: "GET", mode: "cors", url: `${SCOPE}api/changes?collection=messages` },
    { method: "POST", mode: "cors", url: `${SCOPE}app.js` },
    { method: "GET", mode: "cors", url: "https://fake.example/other/app.js" },
  ]) {
    assert.equal(w.run("fetch", { request, clientId: "page-1" }).answered(), undefined, request.url);
  }
});

test("openShell refuses a site name it could not put in a cache name", async () => {
  await assert.rejects(openShell({ site: "../x" }), /site's name/);
});

test("openShell outside a secure context registers nothing and says why", async () => {
  let registered = false;
  const serviceWorker = { register: async () => (registered = true) };
  const r = await openShell({ site: "demo", env: { serviceWorker, secure: false, location: () => SCOPE } });
  assert.equal(r.ok, false);
  assert.match(r.reason, /cannot register a service worker/);
  assert.equal(registered, false);
});

test("openShell registers the site folder's worker with the site's name and scope", async () => {
  const seen = [];
  const registration = { active: { state: "activated", postMessage() {} } };
  const serviceWorker = { register: async (url, opts) => (seen.push([url, opts]), registration) };
  const r = await openShell({ site: "demo", base: "./", env: { serviceWorker, secure: true, location: () => `${SCOPE}index.html` } });
  assert.equal(r.ok, true);
  assert.deepEqual(seen, [[`${SCOPE}sitesync-sw.js?site=demo`, { scope: SCOPE, updateViaCache: "none" }]]);
});

test("openShell reports a worker that could not cache the build", async () => {
  const worker = { state: "redundant", addEventListener() {} };
  const serviceWorker = { register: async () => ({ active: null, installing: worker }) };
  const r = await openShell({ site: "demo", env: { serviceWorker, secure: true, location: () => SCOPE } });
  assert.deepEqual(r, { ok: false, reason: "the build could not be cached" });
});
