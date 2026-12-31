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
    this.listeners = {};
    this.parent = null;
  }
  addEventListener(type, f) {
    (this.listeners[type] ||= []).push(f);
  }
  /** Run the element's listeners for `type`, as a reader's click would; resolves when they have. */
  async fire(type) {
    await Promise.all((this.listeners[type] || []).map((f) => f({ type, target: this })));
  }
  click() {
    return this.fire("click");
  }
  remove() {
    if (!this.parent) return;
    this.parent.children = this.parent.children.filter((c) => c !== this);
    this.parent = null;
  }
  prepend(...cs) {
    for (const c of cs) if (typeof c !== "string") c.parent = this;
    this.children.unshift(...cs.map((c) => (typeof c === "string" ? { text: c } : c)));
  }
  setAttribute(k, v) {
    this.attrs[k] = String(v);
  }
  getAttribute(k) {
    return this.attrs[k] ?? null;
  }
  append(...cs) {
    for (const c of cs) {
      if (typeof c !== "string") c.parent = this;
      this.children.push(typeof c === "string" ? { text: c } : c);
    }
  }
  get textContent() {
    return this.children.map((c) => (c.text !== undefined ? c.text : c.textContent)).join("");
  }
  set textContent(t) {
    this.children = [{ text: String(t) }];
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
  const listeners = {};
  return {
    body: bodyEl,
    visibilityState: "visible",
    listeners,
    addEventListener: (type, f) => (listeners[type] ||= []).push(f),
    removeEventListener: (type, f) => (listeners[type] = (listeners[type] || []).filter((g) => g !== f)),
    /** Run the document's listeners for `type`, as the browser would. */
    fire(type) {
      for (const f of listeners[type] || []) f({ type });
    },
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

/** A window whose listeners a test runs with fire(type). */
export function windowStandIn() {
  const listeners = {};
  return {
    listeners,
    addEventListener: (type, f) => (listeners[type] ||= []).push(f),
    removeEventListener: (type, f) => (listeners[type] = (listeners[type] || []).filter((g) => g !== f)),
    fire(type) {
      for (const f of listeners[type] || []) f({ type });
    },
  };
}

/**
 * A module and an opened site. `opts`: {manifest, copy, host, claude,
 * activated, routes, addresses, files, forms, metas, body,
 * readerDocumentWrites}. It also
 * returns `files`, which a test may change between fetches, the window
 * stand-in and `reloads`, how many times the page asked to reload.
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
  const win = windowStandIn();
  const reloads = { count: 0 };
  const env = {
    window: win,
    reload: () => reloads.count++,
    fetch,
    document: documentWith(metas, { body: opts.body }),
    claude: () => opts.claude,
    setTimeout: timer.setTimeout,
    clearTimeout: timer.clearTimeout,
    activated: () => clicked,
    location: () => "https://site.example/s/index.html",
  };
  if (opts.readerDocumentWrites !== undefined) env.readerDocumentWrites = opts.readerDocumentWrites;
  const mod = createSitesync(env);
  const site = await mod.openSite("./");
  return { mod, site, fetch, timer, files, window: win, reloads, setClicked: (v) => (clicked = v) };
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

/**
 * The artifact runtime's `db` and `user` namespaces, as the runtime's type
 * definitions (db.d.ts and user.d.ts, runtime contract 0.2.114) describe
 * them: `doc(path)` gives a reference whose `get()` resolves a frozen
 * snapshot {id, exists, data(), metadata: {fromCache, hasPendingWrites}} and
 * whose `set(data)` replaces the whole document, last writer wins. It models
 * those calls only; it shows nothing about a live artifact.
 *
 * `docs` maps a path to its body. `reader` is what `user.id()` gives. A test
 * sets `cached` to answer reads from a copy the store has not confirmed, and
 * `refuse` to an error each later `set` rejects with. `reads` and `writes`
 * list every path read and written.
 */
export function fakeDb({ docs = {}, reader = "u_fake_reader" } = {}) {
  const store = { docs: { ...docs }, reads: [], writes: [], cached: false, refuse: null };
  const freeze = (v) => {
    if (v && typeof v === "object") {
      for (const k of Object.keys(v)) freeze(v[k]);
      Object.freeze(v);
    }
    return v;
  };
  store.db = {
    doc(path) {
      if (typeof path !== "string" || path.split("/").length % 2 !== 0) throw new TypeError("not a document path");
      return {
        id: path.split("/").pop(),
        path,
        async get() {
          store.reads.push(path);
          const has = Object.hasOwn(store.docs, path);
          const body = has ? freeze(JSON.parse(JSON.stringify(store.docs[path]))) : undefined;
          return freeze({
            id: path.split("/").pop(),
            exists: has,
            data: () => body,
            metadata: { fromCache: store.cached, hasPendingWrites: false },
          });
        },
        async set(data) {
          if (store.refuse) throw store.refuse;
          store.writes.push(path);
          store.docs[path] = JSON.parse(JSON.stringify(data));
        },
      };
    },
  };
  store.user = { id: async () => reader };
  return store;
}
