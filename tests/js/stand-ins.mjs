// Stand-ins for the browser, so site/shared/sitesync.js runs under
// `node --test`: a small document, a fetch that serves files from a map, a
// timer the test fires by hand, and window.claude with scripted namespaces.

import { createSitesync } from "../../site/shared/sitesync.js";

class Element {
  constructor(tag) {
    this.tagName = tag.toUpperCase();
    this.attrs = {};
    this.className = "";
    this.children = [];
  }
  setAttribute(k, v) {
    this.attrs[k] = String(v);
  }
  getAttribute(k) {
    return this.attrs[k] ?? null;
  }
  append(...cs) {
    for (const c of cs) this.children.push(typeof c === "string" ? { text: c } : c);
  }
  get textContent() {
    return this.children.map((c) => (c.text !== undefined ? c.text : c.textContent)).join("");
  }
}

/** Every element's tag name in a tree, the root included. */
export function tags(node) {
  if (node.text !== undefined) return [];
  return [node.tagName, ...node.children.flatMap(tags)];
}

/** Every element with `tag` in a tree. */
export function find(node, tag) {
  if (node.text !== undefined) return [];
  const here = node.tagName === tag.toUpperCase() ? [node] : [];
  return [...here, ...node.children.flatMap((c) => find(c, tag))];
}

/** A document whose head holds `metas`, a list of [name, content]. */
export function documentWith(metas, { body = false } = {}) {
  const all = metas.map(([name, content]) => ({ name, content }));
  const bodyEl = body ? new Element("body") : undefined;
  // A class selector finds elements in the body whose class list holds it.
  const byClass = (node, c) =>
    node.text !== undefined ? [] : [...(node.className.split(" ").includes(c) ? [node] : []), ...node.children.flatMap((n) => byClass(n, c))];
  const match = (sel) => {
    const m = /^meta\[name="([^"]+)"\]$/.exec(sel);
    if (m) return all.filter((x) => x.name === m[1]);
    const c = /^\.([A-Za-z0-9_-]+)$/.exec(sel);
    return c && bodyEl ? byClass(bodyEl, c[1]) : [];
  };
  return {
    body: bodyEl,
    createElement: (t) => new Element(t),
    querySelector: (sel) => match(sel)[0] || null,
    querySelectorAll: (sel) => match(sel),
  };
}

/** A fetch that serves `files` (path to text) under https://site.example/s/ and records each request. */
export function fetchFrom(files, routes = {}) {
  const calls = [];
  const fn = async (url, init) => {
    const u = new URL(String(url));
    calls.push({ url: u.href, init });
    if (routes[u.pathname]) return routes[u.pathname](init);
    const path = u.pathname.replace(/^\/s\//, "");
    if (u.origin !== "https://site.example" || !(path in files)) {
      return { ok: false, status: 404, text: async () => "", json: async () => ({}) };
    }
    const body = files[path];
    return { ok: true, status: 200, text: async () => body, json: async () => JSON.parse(body) };
  };
  fn.calls = calls;
  return fn;
}

/** A timer the test fires. */
export function manualTimer() {
  const pending = new Map();
  let n = 0;
  return {
    setTimeout(f, ms) {
      pending.set(++n, { f, ms });
      return n;
    },
    clearTimeout(id) {
      pending.delete(id);
    },
    fireAll() {
      const list = [...pending.values()];
      pending.clear();
      for (const p of list) p.f();
    },
    count: () => pending.size,
  };
}

export const COACH = {
  site: "coach",
  copies: ["claude", "chatgpt", "pages"],
  collections: {
    tips: {
      kind: "append",
      reach: "git",
      fields: { text: { type: "text", required: true, max: 280 } },
      on: { claude: "write", chatgpt: "write", pages: { form: "coach-tip" } },
    },
  },
  features: {
    coach: {
      needs: "ai",
      on: {
        claude: "use",
        chatgpt: { link: "claude", reason: "This Site holds no model key, so the coach runs on the Claude copy." },
        pages: { link: "claude", reason: "A static page has no model to ask." },
      },
    },
    "read-aloud": {
      needs: "speech",
      on: { claude: "use", chatgpt: { none: true, reason: "No speech here." }, pages: { none: true, reason: "No speech here." } },
    },
    calendar: {
      needs: "connectors",
      connector: { server: "Calendar", tools: ["list_events"] },
      on: { claude: "use", chatgpt: { none: true, reason: "No connectors here." }, pages: { none: true, reason: "No connectors here." } },
    },
    photos: {
      needs: "upload",
      on: { claude: "use", chatgpt: { none: true, reason: "No uploads here." }, pages: { none: true, reason: "No uploads here." } },
    },
  },
};

/**
 * A module and an opened site. `opts`: {manifest, copy, host, claude,
 * activated, routes, addresses, files, forms, metas, body}.
 */
export async function open(opts = {}) {
  const manifest = opts.manifest || COACH;
  const metas = [["sitesync-copy", opts.copy || "claude"]];
  if (opts.host) metas.push(["sitesync-host", opts.host]);
  if (opts.forms) metas.push(["sitesync-forms", opts.forms]);
  for (const [c, u] of Object.entries(opts.addresses || {})) metas.push(["sitesync-copy-address", `${c} ${u}`]);
  metas.push(...(opts.metas || []));
  const files = {
    "sitesync.json": JSON.stringify(manifest),
    "data/tips.jsonl": "",
    "ai/coach.md": "You are Rowan, a seller.",
    ...(opts.files || {}),
  };
  const fetch = fetchFrom(files, opts.routes || {});
  const timer = manualTimer();
  let clicked = opts.activated ?? true;
  const env = {
    fetch,
    document: documentWith(metas, { body: opts.body }),
    claude: () => opts.claude,
    setTimeout: timer.setTimeout,
    clearTimeout: timer.clearTimeout,
    activated: () => clicked,
    location: () => "https://site.example/s/index.html",
  };
  const mod = createSitesync(env);
  const site = await mod.openSite("./");
  return { mod, site, fetch, timer, setClicked: (v) => (clicked = v) };
}

/** window.claude whose `use(cap)` answers from `namespaces`, recording each call. */
export function fakeClaude(namespaces) {
  const used = [];
  return {
    used,
    use(cap) {
      used.push(cap);
      return Promise.resolve(cap in namespaces ? namespaces[cap] : null);
    },
  };
}
