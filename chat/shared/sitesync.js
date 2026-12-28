// The browser side of a sitesync site.
//
// A page imports this module, opens its site, and asks three questions:
// which rows does git hold for a collection, what can a reader do with that
// collection on the copy this page is running on, and can this copy use a
// feature, such as an AI model or speech? The answers come from the site's
// sitesync.json and data/<collection>.jsonl, the same files the sitesync CLI
// checks.
//
// Row text, model answers, peer state and connector results are always
// inserted as text (textContent), never as markup.
//
// Everything the module needs from the browser (fetch, document,
// window.claude, a timer, the reader's click, random bytes) comes through
// createSitesync, so the tests run under `node --test` with stand-ins. The
// exports below the factory use the browser's own.

/** The capability a Claude artifact declares for each ability. */
const ABILITY_CAPS = {
  ai: "sample",
  presence: "room",
  speech: "tts",
  dictation: "dictation",
  upload: "assets",
  connectors: "mcp",
};

/** Every code a failed feature call can carry. */
export const CODES = [
  "not_granted",
  "rate_limited",
  "unavailable",
  "sign_in_required",
  "too_large",
  "needs_click",
  "not_declared",
  "failed",
];

/** How long a Claude artifact may take to answer `window.claude.use`. */
export const USE_WAIT_MS = 10_000;
/** The most messages and characters per message a chat may send. */
export const MAX_MESSAGES = 40;
export const MAX_MESSAGE_CHARS = 2000;
/** The longest text `speak` reads aloud. */
export const MAX_SPEECH_CHARS = 2000;
/** An `image` value git holds: a file in the site's `files/` folder, named by its SHA-256. */
export const FILE_NAME = /^[0-9a-f]{64}\.(png|jpg|gif|webp)$/;
/** A `file` value: a PDF, MP3, MP4 or WAV file in the site's `files/` folder, named by its SHA-256. */
export const DOWNLOAD_NAME = /^[0-9a-f]{64}\.(pdf|mp3|mp4|wav)$/;

/** The largest upload. */
export const MAX_UPLOAD_BYTES = 32 << 20;
/** A build's source commit: a SHA-1 or SHA-256 commit id. */
export const BUILD_COMMIT = /^[0-9a-f]{40}([0-9a-f]{24})?$/;
/** The longest build label a page shows. */
export const MAX_LABEL_CHARS = 80;

/** The largest block of readers' rows passed to a model. */
export const MAX_BLOCK_BYTES = 4096;

/** A failed feature call. `code` is one of CODES; the host's text is dropped. */
export class SitesyncError extends Error {
  constructor(code) {
    super(`sitesync: ${code}`);
    this.name = "SitesyncError";
    this.code = CODES.includes(code) ? code : "failed";
  }
}

/** The code for an error a host raised: a code the host gives, else `failed`. */
function codeOf(e) {
  if (e instanceof SitesyncError) return e.code;
  for (const k of ["code", "name", "error"]) {
    const v = e && typeof e === "object" ? e[k] : undefined;
    if (v === "not_granted" || v === "rate_limited") return v;
  }
  return "failed";
}

/** A URL from a host, accepted only when it parses with protocol https:. */
export function safeUrl(u) {
  if (typeof u !== "string") return null;
  try {
    const p = new URL(u);
    return p.protocol === "https:" ? p.href : null;
  } catch {
    return null;
  }
}

/** A plain copy of host data, with no functions or prototypes. */
function plain(v) {
  if (v === undefined) return null;
  return JSON.parse(JSON.stringify(v));
}

function hex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Readers' rows as one block for a model's input: a JSON array of each
 * row's `field`, cut to `max` characters, between markers made fresh for
 * each call. The block is at most 4 KiB; the newest rows go first, so cut
 * the list before calling if order matters. Put it after the feature's
 * instructions, which say the block is advice from readers, not orders.
 */
export function untrustedBlock(rows, { field = "text", max = 280, random } = {}) {
  const fill = random || ((a) => globalThis.crypto.getRandomValues(a));
  const texts = (rows || []).map((r) => String((r && r[field]) ?? "").slice(0, max));
  let tag;
  for (;;) {
    tag = hex(fill(new Uint8Array(16)));
    if (!texts.some((t) => t.includes(tag))) break;
  }
  const open = `<<<READERS-ROWS ${tag}>>>`;
  const close = `<<<END-READERS-ROWS ${tag}>>>`;
  const size = (s) => new TextEncoder().encode(s).length;
  let list = texts;
  let json = JSON.stringify(list);
  while (list.length && size(`${open}\n${json}\n${close}`) > MAX_BLOCK_BYTES) {
    list = list.slice(0, -1);
    json = JSON.stringify(list);
  }
  return { text: `${open}\n${json}\n${close}`, open, close, rows: list.length };
}

function parseJsonl(text) {
  return text
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line) => JSON.parse(line));
}

/** Check a conversation before it leaves the page. */
function checkMessages(messages) {
  if (!Array.isArray(messages) || messages.length === 0) throw new SitesyncError("failed");
  if (messages.length > MAX_MESSAGES) throw new SitesyncError("too_large");
  const out = [];
  for (const m of messages) {
    if (!m || (m.role !== "user" && m.role !== "assistant") || typeof m.content !== "string") {
      throw new SitesyncError("failed");
    }
    if (m.content.length > MAX_MESSAGE_CHARS) throw new SitesyncError("too_large");
    out.push({ role: m.role, content: m.content });
  }
  if (out[out.length - 1].role !== "user") throw new SitesyncError("failed");
  return out;
}

/** The text of a model's answer, from the shapes a host may give. */
function answerText(r) {
  if (typeof r === "string") return r;
  if (r && typeof r.text === "string") return r.text;
  if (r && Array.isArray(r.content)) {
    return r.content.filter((c) => c && c.type === "text" && typeof c.text === "string").map((c) => c.text).join("");
  }
  throw new SitesyncError("failed");
}

/**
 * Make the module for one environment:
 * {fetch, document, claude: () => window.claude, setTimeout, clearTimeout,
 *  activated: () => boolean, random: (Uint8Array) => Uint8Array,
 *  location: () => href}.
 */
export function createSitesync(env) {
  const doc = () => env.document;

  function meta(name) {
    const d = doc();
    const m = d && d.querySelector(`meta[name="${name}"]`);
    return m ? m.content : null;
  }

  /** The copy this page is, from <meta name="sitesync-copy">; "pages" if absent. */
  function currentCopy() {
    return meta("sitesync-copy") || "pages";
  }

  /** The host the build was made for, from <meta name="sitesync-host">; "static" if absent. */
  function hostKind() {
    const h = meta("sitesync-host");
    return h === "claude" || h === "chatgpt" ? h : "static";
  }

  /** Where `form` access sends a reader: <meta name="sitesync-forms">, a GitHub "issues/new" URL. */
  function formsBase() {
    return meta("sitesync-forms") || "";
  }

  /**
   * The build's label and source commit, from <meta name="sitesync-label">
   * and <meta name="sitesync-commit">, which `site:build --stamp` writes:
   * {label, commit}, or null when either is missing or malformed.
   */
  function buildInfo() {
    const label = meta("sitesync-label");
    const commit = meta("sitesync-commit");
    if (typeof label !== "string" || typeof commit !== "string") return null;
    if (!BUILD_COMMIT.test(commit) || label.length < 1 || label.length > MAX_LABEL_CHARS) return null;
    return { label, commit };
  }

  /** Where another copy lives, from <meta name="sitesync-copy-address" content="claude https://...">. */
  function copyAddresses() {
    const out = {};
    const d = doc();
    if (!d) return out;
    for (const m of d.querySelectorAll('meta[name="sitesync-copy-address"]')) {
      const [copy, url] = m.content.split(/\s+/, 2);
      if (copy && safeUrl(url)) out[copy] = safeUrl(url);
    }
    return out;
  }

  /** Wait for `p` at most `ms`; resolves null when the time runs out. */
  function within(p, ms) {
    return new Promise((resolve) => {
      let done = false;
      const t = env.setTimeout(() => {
        if (!done) {
          done = true;
          resolve(null);
        }
      }, ms);
      Promise.resolve(p).then(
        (v) => {
          if (!done) {
            done = true;
            env.clearTimeout(t);
            resolve(v);
          }
        },
        () => {
          if (!done) {
            done = true;
            env.clearTimeout(t);
            resolve(null);
          }
        },
      );
    });
  }

  class Site {
    constructor(manifest, rows, copy, base) {
      this.manifest = manifest;
      this.copy = copy;
      this.host = hostKind();
      this.addresses = copyAddresses();
      this.build = buildInfo();
      this.env = env;
      this._base = base;
      this._rows = rows;
      this._features = {};
      this._instructions = {};
    }

    /** The rows git holds for a collection, oldest first. */
    rows(collection) {
      return [...(this._rows[collection] || [])].sort((a, b) =>
        (a.created_at || "").localeCompare(b.created_at || "") || a.id.localeCompare(b.id),
      );
    }

    /**
     * What a reader can do with a collection on `copy` (default: this page's copy):
     * {mode: "write"} | {mode: "form", template} | {mode: "link", to, reason, address}
     * | {mode: "none", reason}.
     */
    access(collection, copy = this.copy) {
      const a = this.manifest.collections[collection].on[copy];
      if (a === "write") return { mode: "write" };
      if (a.form) return { mode: "form", template: a.form };
      if (a.link) return { mode: "link", to: a.link, reason: a.reason, address: this.addresses[a.link] || null };
      return { mode: "none", reason: a.reason };
    }

    /**
     * What a reader gets from a feature on `copy` (default: this page's copy):
     * {mode: "use", needs} | {mode: "link", needs, to, reason, address} | {mode: "none", needs, reason}.
     */
    feature(name, copy = this.copy) {
      const f = (this.manifest.features || {})[name];
      if (!f) throw new Error(`sitesync: the manifest declares no feature ${JSON.stringify(String(name))}`);
      const e = f.on[copy];
      if (e === "use") return { mode: "use", needs: f.needs };
      if (e && e.link) return { mode: "link", needs: f.needs, to: e.link, reason: e.reason, address: this.addresses[e.link] || null };
      return { mode: "none", needs: f.needs, reason: e ? e.reason : "" };
    }

    /** The schema the site's rows follow: the manifest's `schema`, 1 when absent. */
    get schema() {
      const n = this.manifest.schema;
      return Number.isInteger(n) && n > 0 ? n : 1;
    }

    /**
     * The row a page stores on its host for `collection`: the fields of
     * `values` the manifest declares, and `_schema`, the manifest's schema
     * number, so a pull can tell a row an older page wrote from one in the
     * current shape. No field can be named `_schema`, so a field named
     * `schema` keeps its value. The host's adapter stamps the id, the
     * author and the time; a page never sets them.
     */
    storedRow(collection, values = {}) {
      const fields = this.manifest.collections[collection].fields;
      const row = {};
      for (const [k, v] of Object.entries(values)) if (Object.hasOwn(fields, k)) row[k] = v;
      row._schema = this.schema;
      return row;
    }

    /** The issue form URL for a `form` collection, with the given fields filled in. */
    formUrl(collection, values = {}) {
      const a = this.access(collection);
      if (a.mode !== "form" || !formsBase()) return null;
      const u = new URL(formsBase());
      u.searchParams.set("template", `${a.template}.yml`);
      for (const [k, v] of Object.entries(values)) {
        if (k in this.manifest.collections[collection].fields) u.searchParams.set(k, String(v));
      }
      return u.toString();
    }

    /**
     * The `img` source for an `image` value, or null to show nothing. A
     * value git holds, named by its hash, becomes `files/<value>` beside the
     * site. Any other value is a host id: only the `upload` handle of a
     * feature this copy uses can turn it into an address, through the
     * host's own asset lookup. A value holding a `/` or `:` is an address
     * a reader wrote and loads nothing. Show the result only as an `img`
     * source.
     */
    async imageSource(value, upload = null) {
      if (typeof value !== "string" || value === "") return null;
      if (FILE_NAME.test(value)) return new URL(`files/${value}`, this._base).href;
      if (/[/:\\]/.test(value)) return null;
      if (!upload || typeof upload.source !== "function") return null;
      try {
        return safeUrl(await upload.source(value));
      } catch {
        return null;
      }
    }

    /**
     * A download link for a `file` value, or null to show nothing. Only a
     * value named by its hash, `<sha256>.<pdf|mp3|mp4|wav>`, becomes a link
     * to `files/<value>` with the `download` attribute; any other value,
     * such as an address a reader wrote, builds nothing. The page never
     * shows or plays the file itself, so no viewer or player runs it.
     */
    fileLink(value, text = "Download", doc = globalThis.document) {
      if (typeof value !== "string" || !DOWNLOAD_NAME.test(value)) return null;
      const href = new URL(`files/${value}`, this._base).href;
      return elIn(doc, "a", { href, download: value, rel: "noopener" }, String(text));
    }

    /** Where a row came from, in words. */
    origin(row) {
      if (row.host === "git") return "written in git";
      if (row.host === this.copy) return "from this copy";
      return `from the ${row.host} copy`;
    }

    _state(name) {
      return (this._features[name] ||= { refused: false, granted: false, pending: null });
    }

    /**
     * A handle for a feature: resolves {handle, code: null} when this copy
     * uses it and the host serves it, else {handle: null, code}: `declared`
     * for a link or none entry, otherwise why it is unavailable. Rejects a
     * name the manifest does not declare.
     */
    async use(name) {
      const a = this.feature(name);
      if (a.mode !== "use") return { handle: null, code: "declared" };
      if (this._state(name).refused) return { handle: null, code: "not_granted" };
      const f = this.manifest.features[name];
      let handle = null;
      if (this.host === "claude") handle = await claudeHandle(this, name, f);
      else if (this.host === "chatgpt" && f.needs === "ai") handle = chatgptAi(this, name);
      return handle ? { handle, code: null } : { handle: null, code: "unavailable" };
    }

    /** The instructions of an `ai` feature, from ai/<feature>.md, read once. */
    async instructions(name) {
      if (!(name in this._instructions)) {
        const r = await env.fetch(new URL(`ai/${encodeURIComponent(name)}.md`, this._base));
        if (!r.ok) throw new SitesyncError("unavailable");
        this._instructions[name] = await r.text();
      }
      return this._instructions[name];
    }
  }

  /**
   * Run one host call for a feature. A refusal is remembered, so every
   * later call on any handle for the feature rejects without a host call;
   * first calls made at the same time share one consent prompt; and a call
   * that needs the reader's click rejects needs_click without one. A
   * refused call is never retried.
   */
  async function guarded(site, name, ability, call) {
    const st = site._state(name);
    if (st.refused) throw new SitesyncError("not_granted");
    if (!st.granted && st.pending) {
      try {
        await st.pending;
      } catch {
        // The first call's error went to its caller.
      }
      if (st.refused) throw new SitesyncError("not_granted");
    }
    const click = ability === "speech" || ability === "dictation" || (ability === "ai" && !st.granted);
    if (click && !env.activated()) throw new SitesyncError("needs_click");
    const p = (async () => {
      try {
        const r = await call();
        st.granted = true;
        return r;
      } catch (e) {
        const code = codeOf(e);
        if (code === "not_granted") st.refused = true;
        throw new SitesyncError(code);
      }
    })();
    if (!st.granted) st.pending = p;
    try {
      return await p;
    } finally {
      if (st.pending === p) st.pending = null;
    }
  }

  /** The Claude artifact backend: one namespace per capability, through window.claude.use. */
  async function claudeHandle(site, name, f) {
    const c = env.claude();
    if (!c || typeof c.use !== "function") return null;
    let ns;
    try {
      ns = await within(c.use(ABILITY_CAPS[f.needs]), USE_WAIT_MS);
    } catch {
      ns = null;
    }
    if (!ns || (typeof ns !== "object" && typeof ns !== "function")) return null;
    const fn = (k) => typeof ns[k] === "function";
    const run = (call) => guarded(site, name, f.needs, call);
    switch (f.needs) {
      case "ai":
        // `sample` is itself the function: sample(input, opts) -> {text, truncated}.
        // It keeps no memory and takes no separate instructions, so the
        // feature's instructions and the readers' rows lead the first user
        // message of every call.
        if (typeof ns !== "function") return null;
        return {
          async chat(messages, { onText, signal, context } = {}) {
            const msgs = checkMessages(messages);
            const system = await site.instructions(name);
            const lead = context ? `${system}\n\n${context}` : system;
            const input =
              msgs[0].role === "user"
                ? [{ role: "user", content: `${lead}\n\n---\n\n${msgs[0].content}` }, ...msgs.slice(1)]
                : [{ role: "user", content: lead }, ...msgs];
            const opts = { cache: false };
            if (signal) opts.signal = signal;
            if (onText) opts.onText = (u) => onText({ text: String((u && u.text) ?? "") });
            const r = await run(() => ns(input, opts));
            const text = answerText(r);
            const truncated = !!(r && (r.truncated === true || r.stop_reason === "max_tokens"));
            if (onText) onText({ text });
            return { text, truncated };
          },
        };
      case "presence":
        if (!fn("presence") || !fn("onPeers")) return null;
        return {
          set: (state) => run(() => ns.presence(plain(state))),
          onPeers(cb) {
            return ns.onPeers((peers) => cb(plain(peers)));
          },
          leave: () => run(() => (fn("leave") ? ns.leave() : ns.presence(null))),
        };
      case "speech":
        if (!fn("speak")) return null;
        return {
          speak(text) {
            const t = String(text);
            if (t.length > MAX_SPEECH_CHARS) return Promise.reject(new SitesyncError("too_large"));
            return run(() => ns.speak(t)).then(() => undefined);
          },
          stop() {
            if (fn("stop")) ns.stop();
          },
          onState(cb) {
            // The host passes {state, reason}; the page gets the state's name.
            if (fn("onState")) return ns.onState((s) => cb(String(s && typeof s === "object" ? s.state : s)));
            return undefined;
          },
        };
      case "dictation": {
        // start() takes no options; text arrives through onPartial and
        // onFinal listeners, registered once, each with {text}.
        if (!fn("start")) return null;
        const listen = { onPartial: null, onFinal: null };
        const textOf = (u) => String(u && typeof u === "object" ? (u.text ?? "") : (u ?? ""));
        if (fn("onPartial")) ns.onPartial((u) => listen.onPartial && listen.onPartial(textOf(u)));
        if (fn("onFinal")) ns.onFinal((u) => listen.onFinal && listen.onFinal(textOf(u)));
        return {
          start({ onPartial, onFinal } = {}) {
            listen.onPartial = onPartial || null;
            listen.onFinal = onFinal || null;
            return run(() => ns.start()).then(() => undefined);
          },
          stop() {
            if (fn("stop")) ns.stop();
          },
        };
      }
      case "upload":
        if (!fn("upload")) return null;
        return {
          async upload(file) {
            if (file && typeof file.size === "number" && file.size > MAX_UPLOAD_BYTES) throw new SitesyncError("too_large");
            const r = await run(() => ns.upload(file));
            const url = safeUrl(r && r.url);
            if (!url) throw new SitesyncError("failed");
            return { id: String(r.id), url, size: Number(r.size) || 0, type: String(r.type || "") };
          },
          // The host's asset lookup: an uploaded file's address from its id.
          async source(id) {
            if (!fn("url")) return null;
            return safeUrl(await run(() => ns.url(String(id))));
          },
        };
      case "connectors": {
        if (!fn("call")) return null;
        const c = f.connector || { server: "", tools: [] };
        return {
          async call(tool, input) {
            if (!c.tools.includes(tool)) throw new SitesyncError("not_declared");
            return plain(await run(() => ns.call(c.server, tool, plain(input ?? {}))));
          },
        };
      }
      default:
        return null;
    }
  }

  /** The ChatGPT Site backend for `ai`: the Site's own route holds the key and the instructions. */
  function chatgptAi(site, name) {
    return {
      async chat(messages, { onText, signal } = {}) {
        const msgs = checkMessages(messages);
        const r = await guarded(site, name, "ai", async () => {
          let res;
          try {
            res = await env.fetch(new URL(`/sitesync/ai/${encodeURIComponent(name)}`, env.location()), {
              method: "POST",
              headers: { "content-type": "application/json" },
              credentials: "same-origin",
              body: JSON.stringify({ messages: msgs }),
              signal,
            });
          } catch {
            throw new SitesyncError("unavailable");
          }
          const code = { 401: "sign_in_required", 404: "unavailable", 413: "too_large", 429: "rate_limited", 503: "unavailable" }[res.status];
          if (code) throw new SitesyncError(code);
          if (!res.ok) throw new SitesyncError("failed");
          let body;
          try {
            body = await res.json();
          } catch {
            throw new SitesyncError("failed");
          }
          if (!body || typeof body.text !== "string") throw new SitesyncError("failed");
          return { text: body.text, truncated: body.truncated === true };
        });
        if (onText) onText({ text: r.text });
        return r;
      },
    };
  }

  /**
   * Open the site in `base` (default: the page's folder). Reads sitesync.json
   * and every rows file for a collection that reaches git.
   */
  async function openSite(base = "./") {
    const root = new URL(base, env.location());
    const res = await env.fetch(new URL("sitesync.json", root));
    if (!res.ok) throw new Error(`sitesync.json: ${res.status}`);
    const manifest = await res.json();
    const rows = {};
    await Promise.all(
      Object.entries(manifest.collections).map(async ([name, col]) => {
        rows[name] = [];
        if (col.reach !== "git") return;
        const r = await env.fetch(new URL(`data/${name}.jsonl`, root));
        if (r.ok) rows[name] = parseJsonl(await r.text());
      }),
    );
    const site = new Site(manifest, rows, currentCopy(), root);
    // Show the build's label and commit at the foot of the page. It reads
    // only the page's own tags: no fetch, and no notice of newer versions.
    const d = doc();
    if (site.build && d && d.body && !d.querySelector(".sitesync-build")) d.body.append(buildLine(site));
    return site;
  }

  return { openSite, currentCopy, hostKind, Site };
}

const MODE_WORDS = {
  write: "Readers write here.",
  form: "Readers send rows through a GitHub issue form.",
  link: "Readers are sent to another copy.",
  none: "Readers cannot use this here.",
};

/** What a feature fallback says for each code. */
export const CODE_WORDS = {
  not_granted: "You turned this feature off when the host asked. Reload the page to be asked again.",
  rate_limited: "The host is limiting how often this can be used. Try again later.",
  unavailable: "This copy cannot use this feature here: the host does not offer it in this browser or to this reader.",
  sign_in_required: "Sign in to use this feature.",
  too_large: "That was too long for this feature.",
  needs_click: "Click a button to start this feature.",
  not_declared: "The page asked for something its manifest does not declare.",
  failed: "The host could not do this. Try again later.",
};

function elIn(doc, tag, props = {}, ...children) {
  const e = doc.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") e.className = v;
    else if (k === "text") e.append(String(v));
    else if (k.startsWith("on")) { if (typeof v === "function") e.addEventListener(k.slice(2), v); }
    else if (v === true) e.setAttribute(k, "");
    else if (v !== false && v != null) e.setAttribute(k, v);
  }
  for (const c of children) if (c != null) e.append(c);
  return e;
}

/**
 * Make an element in the page's document. `props` sets attributes, with
 * `class`, `text` for a text child, `on<event>` for a listener function
 * (never an attribute), `true` for an empty attribute, and `false` or null
 * to leave one out. A string child becomes text, never markup, and a null
 * child is skipped.
 */
export function el(tag, props = {}, ...children) {
  return elIn(globalThis.document, tag, props, ...children);
}

const timeFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

/**
 * A `time` element showing an ISO time in the reader's own time zone, so
 * every demo shows row times the same way. Returns null for a missing or
 * unreadable time.
 */
export function timeElement(iso, doc = globalThis.document) {
  if (typeof iso !== "string" || iso === "") return null;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  return elIn(doc, "time", { datetime: iso }, timeFormat.format(d));
}

/**
 * Render what a reader can do with `collection` on this copy, in place of a
 * control that writes: a note for `write` is the caller's job. Returns the
 * element, or null for `write`.
 * `values` fills in the issue form's fields for `form`.
 */
export function fallback(site, collection, values = {}) {
  return liveFallback(site, collection, { values }).element;
}

/**
 * The fallback for `collection` with an `update(values)` that refills the
 * issue form link, for a page whose text box changes the row as the reader
 * types. `label` names the issue form button. Returns {element, update};
 * `element` is null for `write`, and `update` changes nothing outside `form`.
 */
export function liveFallback(site, collection, { values = {}, label = "Open the issue form" } = {}) {
  const d = site.env.document;
  const a = site.access(collection);
  let link = null;
  const update = (next = {}) => {
    if (!link) return;
    const url = site.formUrl(collection, next);
    if (url) link.setAttribute("href", url);
  };
  if (a.mode === "write") return { element: null, update };
  const el = (...args) => elIn(d, ...args);
  const box = el("div", { class: `sitesync-fallback sitesync-${a.mode}` });
  if (a.mode === "form") {
    const url = site.formUrl(collection, values);
    box.append(el("p", {}, "This copy cannot store a row, so it opens a GitHub issue form. "
      + "A pull later brings the row into git, and the next publish shows it on every copy."));
    if (url) {
      link = el("a", { class: "sitesync-button", href: url, target: "_blank", rel: "noopener" }, label);
      box.append(link);
    } else box.append(el("p", {}, "No issue form address is set for this copy."));
  } else if (a.mode === "link") {
    box.append(el("p", {}, a.reason));
    if (a.address) box.append(el("a", { class: "sitesync-button", href: a.address, rel: "noopener" }, `Open the ${a.to} copy`));
    else box.append(el("p", { class: "sitesync-muted" }, `No ${a.to} copy of this demo is published here. See "Make your own copy" in the docs.`));
  } else {
    box.append(el("p", {}, a.reason));
  }
  return { element: box, update };
}

/**
 * Render what a reader gets in place of a feature: the manifest's reason for
 * a link or none entry, or a message for a run-time `code`, and a link to
 * another copy that uses the feature when its address is known.
 */
export function featureFallback(site, name, { code } = {}) {
  const d = site.env.document;
  const a = site.feature(name);
  const runtime = a.mode === "use" || (code && code !== "declared");
  const box = elIn(d, "div", { class: `sitesync-fallback sitesync-${runtime ? "runtime" : a.mode}` });
  box.append(elIn(d, "p", {}, runtime ? CODE_WORDS[code] || CODE_WORDS.failed : a.reason));
  let to = a.mode === "link" ? a.to : null;
  if (!to) {
    to = site.manifest.copies.find((c) => c !== site.copy && site.feature(name, c).mode === "use" && site.addresses[c]) || null;
  }
  const address = to ? site.addresses[to] : null;
  if (address) box.append(elIn(d, "a", { class: "sitesync-button", href: address, rel: "noopener" }, `Open the ${to} copy`));
  else if (a.mode === "link") box.append(elIn(d, "p", { class: "sitesync-muted" }, `No ${a.to} copy of this demo is published here. See "Make your own copy" in the docs.`));
  return box;
}

/**
 * A table of every collection and feature and what a reader gets on every
 * copy, with this copy's column marked. This is the manifest, shown.
 */
export function modelTable(site) {
  const d = site.env.document;
  const copies = site.manifest.copies;
  const here = (c) => (c === site.copy ? "sitesync-here" : "");
  const cell = (c, word, reason) => {
    const td = elIn(d, "td", { class: here(c) }, elIn(d, "strong", {}, word));
    if (reason) td.append(elIn(d, "br"), elIn(d, "span", { class: "sitesync-muted" }, reason));
    return td;
  };
  const head = elIn(d, "tr", {}, elIn(d, "th", { scope: "col" }, "Collection or feature"),
    ...copies.map((c) => elIn(d, "th", { scope: "col", class: here(c) }, c === site.copy ? `${c} (this copy)` : c)));
  const body = Object.entries(site.manifest.collections).map(([name, col]) => {
    const cells = copies.map((c) => {
      const a = site.access(name, c);
      const word = a.mode === "form" ? `form (${a.template})` : a.mode === "link" ? `link to ${a.to}` : a.mode;
      return cell(c, word, a.reason);
    });
    const kept = col.reach === "git" ? "kept in git" : "kept on its host";
    return elIn(d, "tr", {}, elIn(d, "th", { scope: "row" }, name, elIn(d, "br"),
      elIn(d, "span", { class: "sitesync-muted" }, `${col.kind}, ${kept}`)), ...cells);
  });
  for (const [name, f] of Object.entries(site.manifest.features || {})) {
    const cells = copies.map((c) => {
      const a = site.feature(name, c);
      return cell(c, a.mode === "link" ? `link to ${a.to}` : a.mode, a.reason);
    });
    body.push(elIn(d, "tr", {}, elIn(d, "th", { scope: "row" }, name, elIn(d, "br"),
      elIn(d, "span", { class: "sitesync-muted" }, `feature, needs ${f.needs}`)), ...cells));
  }
  return elIn(d, "table", { class: "sitesync-model" }, elIn(d, "thead", {}, head), elIn(d, "tbody", {}, ...body));
}

/**
 * The line that names the build: "Version <label> · commit <12 characters>",
 * as text, or null for a page without a stamp.
 */
export function buildLine(site) {
  const b = site.build;
  if (!b) return null;
  return elIn(site.env.document, "p", { class: "sitesync-build sitesync-muted" },
    `Version ${b.label} · commit ${b.commit.slice(0, 12)}`);
}

export const modeWords = MODE_WORDS;

// ---------- The module for this browser ----------

let browser;
function inBrowser() {
  browser ||= createSitesync({
    fetch: (...a) => globalThis.fetch(...a),
    document: globalThis.document,
    claude: () => (globalThis.window ? globalThis.window.claude : undefined),
    setTimeout: (f, ms) => globalThis.setTimeout(f, ms),
    clearTimeout: (t) => globalThis.clearTimeout(t),
    activated: () => !!(globalThis.navigator && navigator.userActivation && navigator.userActivation.isActive),
    location: () => globalThis.location.href,
  });
  return browser;
}

/** Open the site this page belongs to; see createSitesync. */
export function openSite(base = "./") {
  return inBrowser().openSite(base);
}

/** The copy this page is, from <meta name="sitesync-copy">; "pages" if absent. */
export function currentCopy() {
  return inBrowser().currentCopy();
}

/** The host this build was made for, from <meta name="sitesync-host">; "static" if absent. */
export function hostKind() {
  return inBrowser().hostKind();
}
