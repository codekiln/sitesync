// The app shell service worker: it keeps one build of a site in Cache
// Storage, so the page opens with no network, and swaps to a newer build only
// once every file of that build is cached.
//
// A site opts in with three things in its build's root folder, beside its
// index.html:
//
// - `sitesync-sw.js`, holding the one line
//   `importScripts("shared/sitesync-sw.js");`. The root file gives the
//   worker the site's folder as its scope; this file holds the logic.
// - `sitesync-shell.json`, `{"files": ["index.html", ...]}`: every file the
//   page needs to open, as paths relative to that folder.
// - `sitesync-build.json`, written by `sitesync stamp`. Its `version` names
//   the build.
//
// The page then calls `site.openShell()` from sitesync.js. A page that does
// not call it registers no worker.
//
// How it works (design: openspec/changes/archive/2026-12-29-add-offline-sync-contract/design.md,
// D2 and "The app shell"):
//
// - Each build's files go in the cache `sitesync:<site>:<version>`. The
//   cache `sitesync:<site>:@current` names the build that is complete; `@`
//   cannot appear in a version, so it never names a build.
// - A navigation in scope is answered from the current build, then the
//   worker asks the network for `sitesync-build.json`. When its version is
//   new, the worker fetches that build's `sitesync-shell.json` and every file
//   it lists, asks for the stamp again, and keeps the new build only if the
//   stamp did not change meanwhile. Only then does `@current` name it.
// - A page keeps the build it opened with: every other request from that page
//   is answered from the same build's cache, even after a newer build is
//   complete. A build's cache is deleted once no open page uses it.
// - Only caches whose name starts with `sitesync:<site>:` are ever deleted.
// - A page can ask for the check at once with `site.openShell()`'s `update`.
// - A request for a file the build does not list goes to the network as if
//   no worker were there.
//
// Every stamp, list and file comes from the host, so each is checked before
// it is used: a version holds only the characters `git describe` gives a tag,
// and a listed path stays inside the scope.
"use strict";

(() => {
  /** A site name, as the manifest allows it. */
  const SITE = /^[a-z0-9_-]{1,64}$/;
  /** A build version: what `sitesync stamp` allows in a tag, plus the `-g` hash form. */
  const VERSION = /^[A-Za-z0-9._+-]{1,80}$/;
  /** A listed path: relative, with no query, fragment, backslash or empty segment. */
  const PATH = /^[A-Za-z0-9._~!$&'()*+,;=:@%-]+(\/[A-Za-z0-9._~!$&'()*+,;=:@%-]+)*\/?$/;
  /** The most files one build may list. */
  const MAX_FILES = 2000;
  const STAMP = "sitesync-build.json";
  const SHELL = "sitesync-shell.json";

  const site = new URL(self.location.href).searchParams.get("site") || "";
  if (!SITE.test(site)) throw new Error(`sitesync-sw: ${JSON.stringify(site)} is not a site name`);
  const scope = self.registration.scope;
  const prefix = `sitesync:${site}:`;
  const POINTER = `${prefix}@current`;
  /** Which build each open page was given, by client id. A restarted worker starts empty. */
  const pageBuild = new Map();
  /** The files of each build this worker has seen complete: version → Set of URLs. */
  const listed = new Map();
  /** The current build: { version, files: Set of URLs }, null when none, undefined until read. */
  let current;
  let updating = null;

  /** The URL a listed path names, or null when it leaves the scope. */
  function inScope(path) {
    if (typeof path !== "string" || !PATH.test(path)) return null;
    if (path.split("/").some((s) => s === "." || s === ".." || /^%2e/i.test(s) || /%2f|%5c/i.test(s))) return null;
    const u = new URL(path, scope);
    return u.href.startsWith(scope) ? u.href : null;
  }

  /** The URL a request is kept under: no query or fragment, and a folder's index.html. */
  function keyOf(href) {
    const u = new URL(href);
    u.search = "";
    u.hash = "";
    if (u.pathname.endsWith("/")) u.pathname += "index.html";
    return u.href;
  }

  /** Fetch from the network, bypassing the HTTP cache; refuse anything but a plain 200. */
  async function fresh(href) {
    const r = await fetch(href, { cache: "no-store", credentials: "same-origin", redirect: "error" });
    if (r.status !== 200 || r.type !== "basic") throw new Error(`${href}: ${r.status}`);
    return r;
  }

  /** The version a stamp names; throws when the stamp is missing or malformed. */
  async function stampVersion(r) {
    const s = await r.clone().json();
    const v = s && typeof s === "object" ? s.version : undefined;
    if (typeof v !== "string" || !VERSION.test(v)) throw new Error(`${STAMP}: no build version`);
    return v;
  }

  /** The files a shell list names, as URLs; throws on any path outside the scope. */
  async function shellFiles(r) {
    const s = await r.clone().json();
    const files = s && typeof s === "object" ? s.files : undefined;
    if (!Array.isArray(files) || files.length > MAX_FILES) throw new Error(`${SHELL}: expected a list of at most ${MAX_FILES} files`);
    const out = new Set();
    for (const f of files) {
      const u = inScope(f);
      if (!u) throw new Error(`${SHELL}: ${JSON.stringify(String(f)).slice(0, 80)} is not a path inside the site`);
      out.add(keyOf(u));
    }
    out.add(keyOf(new URL(STAMP, scope).href));
    out.add(keyOf(new URL(SHELL, scope).href));
    return out;
  }

  /** Read the current build from Cache Storage, once per worker start. */
  async function load() {
    if (current !== undefined) return current;
    const r = (await caches.has(POINTER)) ? await (await caches.open(POINTER)).match("build") : undefined;
    const version = r ? await r.text() : "";
    if (!VERSION.test(version) || !(await caches.has(prefix + version))) return (current = null);
    const files = new Set((await (await caches.open(prefix + version)).keys()).map((q) => q.url));
    listed.set(version, files);
    return (current = { version, files });
  }

  /**
   * Cache the build the host serves now, if it is not the current one, and
   * make it current once every file is cached and the stamp held still.
   */
  function update() {
    updating ||= (async () => {
      await load();
      const stamp = await fresh(new URL(STAMP, scope).href);
      const version = await stampVersion(stamp);
      if (current && current.version === version) return tidy();
      const name = prefix + version;
      await caches.delete(name); // a fill that stopped part way
      const cache = await caches.open(name);
      try {
        const shell = await fresh(new URL(SHELL, scope).href);
        const files = await shellFiles(shell);
        const own = new Set([keyOf(shell.url), keyOf(stamp.url)]);
        for (const href of files) {
          if (own.has(href)) continue;
          await cache.put(href, await fresh(href));
        }
        await cache.put(keyOf(shell.url), shell);
        // The stamp is asked for again last: had the host published another
        // build part way, some files would be from each, so nothing is kept.
        const again = await fresh(stamp.url);
        if ((await stampVersion(again)) !== version) throw new Error(`${STAMP}: the build changed while it was being cached`);
        await cache.put(keyOf(stamp.url), again);
        await (await caches.open(POINTER)).put("build", new Response(version));
        listed.set(version, files);
        current = { version, files };
      } catch (e) {
        await caches.delete(name);
        throw e;
      }
      await tidy();
    })().finally(() => (updating = null));
    return updating;
  }

  /** Remove this site's build caches that are neither current nor used by an open page. */
  async function tidy() {
    const open = new Set((await self.clients.matchAll({ type: "window" })).map((c) => c.id));
    for (const id of pageBuild.keys()) if (!open.has(id)) pageBuild.delete(id);
    const keep = new Set([POINTER, current && prefix + current.version, ...[...pageBuild.values()].map((v) => prefix + v)]);
    for (const name of await caches.keys()) {
      if (name.startsWith(prefix) && !keep.has(name)) await caches.delete(name);
    }
    for (const v of listed.keys()) if (!keep.has(prefix + v)) listed.delete(v);
  }

  /** The cached answer for `href` from `version`'s build, or undefined. */
  async function fromBuild(version, href) {
    return (await caches.open(prefix + version)).match(keyOf(href));
  }

  async function navigate(event) {
    const build = await load().catch(() => null);
    const href = keyOf(event.request.url);
    if (build && build.files.has(href)) {
      const r = await fromBuild(build.version, href);
      if (r) {
        if (event.resultingClientId) pageBuild.set(event.resultingClientId, build.version);
        event.waitUntil(update().catch(() => {}));
        return r;
      }
    }
    event.waitUntil(update().catch(() => {}));
    return fetch(event.request);
  }

  async function subresource(event) {
    const build = await load().catch(() => null);
    const version = pageBuild.get(event.clientId) || (build && build.version);
    const r = version && (await fromBuild(version, event.request.url));
    return r || fetch(event.request);
  }

  // A page may ask for a check now: it posts "sitesync:update" with a
  // MessagePort, and hears back {ok, version} or {ok: false, error}.
  self.addEventListener("message", (event) => {
    const port = event.ports && event.ports[0];
    if (event.data !== "sitesync:update" || !port) return;
    event.waitUntil(
      update().then(
        () => port.postMessage({ ok: true, version: current ? current.version : null }),
        (e) => port.postMessage({ ok: false, error: String(e && e.message ? e.message : e) }),
      ),
    );
  });
  self.addEventListener("install", (event) => event.waitUntil(update()));
  self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim().then(tidy)));
  self.addEventListener("fetch", (event) => {
    const req = event.request;
    if (req.method !== "GET" || !req.url.startsWith(scope)) return;
    if (req.mode === "navigate") return event.respondWith(navigate(event));
    // Decide now whether to answer: a file the current build does not list
    // goes to the network from the page itself, untouched by this worker.
    // Before the worker has read its cache it cannot tell, so it answers and
    // falls back to the network.
    if (current === undefined) return event.respondWith(subresource(event));
    const version = pageBuild.get(event.clientId) || (current && current.version);
    const files = version && listed.get(version);
    if (files && files.has(keyOf(req.url))) event.respondWith(subresource(event));
  });
})();
