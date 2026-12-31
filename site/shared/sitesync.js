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
/**
 * Where a page finds the build's changelog page: the file at the build's
 * top, reached from a page up to 16 folders down. Nothing else is linked.
 */
export const CHANGELOG_PATH = /^(\.\.\/){0,16}sitesync-changelog\.html$/;

/** A label a stamp may hold: what `sitesync stamp` allows. */
export const BUILD_LABEL = /^[A-Za-z0-9 ._:+()/-]{1,80}$/;
/** The largest stamp file the update check reads, in characters. */
export const MAX_STAMP_CHARS = 16_384;
/** How long the update check waits for the stamp file. */
export const STAMP_WAIT_MS = 10_000;
/** The least time between two update checks, however often the page gains focus. */
export const CHECK_GAP_MS = 60_000;

/** A reader's id in a Claude artifact, as `pull --from claude` accepts it: letters, digits and `_`, at most 64. */
export const READER_ID = /^[A-Za-z0-9_]{1,64}$/;
/** A row's `created_at` a page may store: a UTC time to the second, or finer. */
export const ROW_TIME = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,9})?Z$/;
/** The largest document a Claude artifact's database stores, serialized. */
export const MAX_DOCUMENT_BYTES = 256 * 1024;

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
 *  location: () => href, window, reload: () => void}.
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

  /**
   * What the build added to the name of each text file the page reads, its
   * rows files and its ai features' instructions: ".txt" when
   * <meta name="sitesync-text-suffix" content=".txt">, on a host that does
   * not serve .jsonl or .md; otherwise nothing. Any other value is ignored.
   */
  function textSuffix() {
    return meta("sitesync-text-suffix") === ".txt" ? ".txt" : "";
  }

  /** Where `form` access sends a reader: <meta name="sitesync-forms">, a GitHub "issues/new" URL. */
  function formsBase() {
    return meta("sitesync-forms") || "";
  }

  /**
   * The build's label and source commit, from <meta name="sitesync-label">
   * and <meta name="sitesync-commit">, which `site:build --stamp` writes:
   * {label, commit, changelog}, or null when either is missing or
   * malformed. `changelog` is the page's path to the build's changelog
   * page, from <meta name="sitesync-changelog">, when it matches
   * CHANGELOG_PATH; otherwise null.
   */
  function buildInfo() {
    const label = meta("sitesync-label");
    const commit = meta("sitesync-commit");
    if (typeof label !== "string" || typeof commit !== "string") return null;
    if (!BUILD_COMMIT.test(commit) || label.length < 1 || label.length > MAX_LABEL_CHARS) return null;
    const c = meta("sitesync-changelog");
    return { label, commit, changelog: typeof c === "string" && CHANGELOG_PATH.test(c) ? c : null };
  }

  /**
   * Show the build line at the foot of the page, from the page's own tags,
   * once: a page that already shows one gets no second. It fetches nothing
   * and never says a newer version exists. Returns the line, or null.
   */
  function showBuild() {
    const d = doc();
    const b = buildInfo();
    if (!b || !d || !d.body || d.querySelector(".sitesync-build")) return null;
    const line = lineFor(d, b);
    d.body.append(line);
    return line;
  }

  /**
   * Watch for a newer build of this page, on the GitHub Pages copy only.
   * Each time the page becomes visible or gains focus, it fetches the
   * build's own stamp, sitesync-build.json, beside the changelog page the
   * page's tag names, and shows a notice when the stamp names another
   * commit than the page's. The reader chooses whether to update; the page
   * never reloads by itself. Before the reload, it runs each function in
   * `saves`, in order; if one fails, the page stays and says so.
   *
   * A stamp that cannot be fetched, or that is not a stamp, is ignored:
   * no notice and no message. The checks are at least CHECK_GAP_MS apart
   * and never overlap. A page on another copy, or one without its stamp
   * tags, fetches nothing. Returns {check, stop}, or null when inactive.
   */
  function watchForUpdate({ site = null, saves = [] } = {}) {
    const d = doc();
    const b = buildInfo();
    if (currentCopy() !== "pages" || hostKind() !== "static" || !b || !b.changelog || !d) return null;
    const stampUrl = new URL(b.changelog.replace(/sitesync-changelog\.html$/, "sitesync-build.json"), env.location()).href;
    const win = env.window || null;
    let busy = false;
    let resting = false;
    let shownFor = null;
    let notice = null;
    let stopped = false;

    async function fetchStamp() {
      const res = await env.fetch(stampUrl, { cache: "no-store", credentials: "same-origin", redirect: "error" });
      if (!res || !res.ok) return null;
      const text = await res.text();
      if (typeof text !== "string" || text.length > MAX_STAMP_CHARS) return null;
      const s = JSON.parse(text);
      if (!s || typeof s !== "object" || s.v !== 1) return null;
      if (typeof s.source_commit !== "string" || !BUILD_COMMIT.test(s.source_commit)) return null;
      if (typeof s.label !== "string" || !BUILD_LABEL.test(s.label)) return null;
      if (site !== null && s.site !== site) return null;
      return { commit: s.source_commit, label: s.label };
    }

    async function check() {
      if (stopped || busy || resting) return;
      busy = true;
      resting = true;
      env.setTimeout(() => {
        resting = false;
      }, CHECK_GAP_MS);
      let stamp = null;
      try {
        stamp = await within(fetchStamp(), STAMP_WAIT_MS);
      } catch {
        stamp = null;
      } finally {
        busy = false;
      }
      if (stopped || !stamp || stamp.commit === b.commit || stamp.commit === shownFor) return;
      show(stamp);
    }

    function show(stamp) {
      shownFor = stamp.commit;
      if (notice) notice.remove();
      notice = noticeFor(d, stamp, async () => {
        for (const save of saves) await save();
        env.reload();
      }, () => {
        notice.remove();
        notice = null;
      });
      if (d.body) d.body.prepend(notice);
    }

    const onVisible = () => {
      if (d.visibilityState === undefined || d.visibilityState === "visible") check();
    };
    const onFocus = () => check();
    if (typeof d.addEventListener === "function") d.addEventListener("visibilitychange", onVisible);
    if (win && typeof win.addEventListener === "function") win.addEventListener("focus", onFocus);
    return {
      check,
      stop() {
        stopped = true;
        if (typeof d.removeEventListener === "function") d.removeEventListener("visibilitychange", onVisible);
        if (win && typeof win.removeEventListener === "function") win.removeEventListener("focus", onFocus);
      },
    };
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
      this._saves = [];
      this.update = null;
    }

    /**
     * Run `save` before the page reloads for a newer build, such as one that
     * keeps a draft with keepDraft. It may return a promise; if it throws
     * or rejects, the page does not reload and tells the reader why.
     */
    saveBeforeUpdate(save) {
      if (typeof save !== "function") throw new Error("sitesync: saveBeforeUpdate needs a function");
      this._saves.push(save);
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
     * Open `account`'s local store and outbox on this browser, for a page
     * that works offline. See openLocal; `site` and `schema` come from the
     * manifest.
     */
    openLocal(options) {
      return openLocal({ ...options, site: this.manifest.site, schema: this.schema });
    }

    /**
     * Keep this build in the browser so the page opens offline. See
     * openShell; `site` comes from the manifest and `base` is the site's folder.
     */
    openShell(options = {}) {
      return openShell({ ...options, site: this.manifest.site, base: this._base });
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

    /**
     * A writer for the reader's own rows of `collection` on a Claude
     * artifact, or null. It is null on every published copy: only an
     * environment made with `readerDocumentWrites: true`, as the tests
     * make, turns it on, and the module pages import never does. See
     * claudeReaderWriter for what it writes and refuses.
     */
    async readerWriter(collection) {
      if (env.readerDocumentWrites !== true || this.host !== "claude") return null;
      if (!Object.hasOwn(this.manifest.collections, collection)) return null;
      if (this.access(collection).mode !== "write") return null;
      return claudeReaderWriter(this, collection);
    }

    /**
     * A writer for the reader's rows of `collection` on a ChatGPT Site, or
     * null. It keeps each write in the reader's outbox (see openLocal) and
     * sends it to the Site's own `POST /api/write` route, whose Worker takes
     * the writer from the host's sign-in. It is null on every published
     * copy: only an environment made with `hostRowWrites: true`, as the
     * tests make, turns it on, and the module pages import never does. See
     * chatgptRowWriter for what it asks the Site and how it reads answers.
     */
    async hostWriter(collection) {
      if (env.hostRowWrites !== true || this.host !== "chatgpt") return null;
      if (!Object.hasOwn(this.manifest.collections, collection)) return null;
      if (this.access(collection).mode !== "write") return null;
      return chatgptRowWriter(this, collection);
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

    /** The instructions of an `ai` feature, from ai/<feature>.md (plus any text suffix), read once. */
    async instructions(name) {
      if (!(name in this._instructions)) {
        const r = await env.fetch(new URL(`ai/${encodeURIComponent(name)}.md${textSuffix()}`, this._base));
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

  /**
   * The reader's own document on a Claude artifact, `readers/<id>`, where
   * `<id>` is the id the artifact's `user` namespace gives this viewer.
   * `write(values, {id, at})` reads the document, adds the row to the
   * collection's list under the page's row id `id` (an `append` row whose
   * id is already there writes nothing; a `state` row replaces the row
   * with that id), keeps every other row and key as read, and writes the
   * whole document back with `set`. It resolves {row, written}.
   *
   * `set` replaces the whole document and the last writer wins, so two
   * devices of one reader that save at once can lose a row. That is why
   * the writer is off on published copies; see "Where readers' rows live"
   * in docs/adapters.md. The calls follow the runtime's type definitions;
   * no live artifact has run them.
   *
   * It writes nothing and rejects when the read is not confirmed by the
   * store (`unavailable`), when the document is not one it can read
   * safely or the row id is not ROW_ID (`failed`), or when the document
   * would pass MAX_DOCUMENT_BYTES (`too_large`). A rejected read or
   * write rejects with the host's code, its text dropped. Writes run one
   * at a time.
   */
  /**
   * The reader's account id on a ChatGPT Site, for the local store's name:
   * the opaque id the Site's `GET /api/account` answers, or null when the
   * reader is not signed in, the Site keeps no rows, or the answer is not one.
   */
  async function chatgptAccount() {
    let res;
    try {
      res = await env.fetch(new URL("/api/account", env.location()), { credentials: "same-origin", cache: "no-store" });
    } catch {
      return null;
    }
    if (!res.ok) return null;
    let body;
    try {
      body = await res.json();
    } catch {
      return null;
    }
    return body && body.ok === true && typeof body.account === "string" && /^[0-9a-f]{64}$/.test(body.account) ? body.account : null;
  }

  /**
   * The outbox's `send` for a ChatGPT Site: one write to `POST /api/write`.
   * It throws when the write may not have arrived or may be accepted later,
   * so the outbox tries again with the same mutation id: a network failure,
   * an answer that is not JSON, 401 (signed out meanwhile) or a 5xx. A 409
   * or another 4xx is the host's refusal, kept in the outbox for the reader.
   */
  async function chatgptSend(write) {
    const res = await env.fetch(new URL("/api/write", env.location()), {
      method: "POST",
      headers: { "content-type": "application/json" },
      credentials: "same-origin",
      cache: "no-store",
      body: JSON.stringify(write),
    });
    if (res.status === 401 || res.status >= 500) throw new Error(`sitesync: the Site answered ${res.status}`);
    const body = await res.json();
    if (!body || typeof body !== "object") throw new Error("sitesync: the Site's answer is not an object");
    if (res.status === 200 && body.ok === true && body.row && typeof body.row === "object") {
      return { ok: true, applied: body.applied === true, row: plain(body.row) };
    }
    if (res.status === 200) throw new Error("sitesync: the Site's answer holds no row");
    const answer = { ok: false };
    if (body.conflict === true) {
      answer.conflict = true;
      answer.row = body.row && typeof body.row === "object" ? plain(body.row) : null;
    }
    answer.error = typeof body.error === "string" ? body.error.slice(0, 200) : `refused with ${res.status}`;
    return answer;
  }

  /**
   * The ChatGPT row writer: the reader's opaque account, their outbox, and
   * `write(values, {id, base, at})`, which keeps one write and sends the
   * outbox. An `append` row's id is its mutation id, which the outbox
   * chooses, so `id` is used only for a `state` row. Resolves to null when
   * the Site gives no account or the browser cannot keep an outbox.
   */
  async function chatgptRowWriter(site, collection) {
    const account = await chatgptAccount();
    if (!account) return null;
    let local;
    try {
      local = await site.openLocal({ account, send: chatgptSend });
    } catch {
      return null;
    }
    const kind = site.manifest.collections[collection].kind;
    return {
      local,
      /** Keep one write and send the outbox; resolves to the kept entry, with its `mutation`. */
      async write(values, { id, base = null, at } = {}) {
        const w = { collection, kind, fields: site.storedRow(collection, values) };
        if (typeof at === "string") w.at = at;
        if (kind === "state") Object.assign(w, { id, base });
        const entry = await local.add(w);
        await local.flush();
        return entry;
      },
      /** Whether the write with `mutation` has left the outbox, confirmed by the Site. */
      async sent(mutation) {
        return !(await local.list()).some((w) => w.mutation === mutation);
      },
    };
  }

  async function claudeReaderWriter(site, collection) {
    const c = env.claude();
    if (!c || typeof c.use !== "function") return null;
    const ask = async (cap) => {
      try {
        return await within(c.use(cap), USE_WAIT_MS);
      } catch {
        return null;
      }
    };
    const [user, db] = await Promise.all([ask("user"), ask("db")]);
    if (!user || typeof user.id !== "function" || !db || typeof db.doc !== "function") return null;
    let reader;
    try {
      reader = await within(user.id(), USE_WAIT_MS);
    } catch {
      reader = null;
    }
    if (typeof reader !== "string" || !READER_ID.test(reader)) return null;
    let ref;
    try {
      ref = db.doc(`readers/${reader}`);
    } catch {
      return null;
    }
    if (!ref || typeof ref.get !== "function" || typeof ref.set !== "function") return null;
    const kind = site.manifest.collections[collection].kind;
    const failed = () => new SitesyncError("failed");
    const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

    async function once(values, opts) {
      const id = opts && opts.id;
      if (typeof id !== "string" || !ROW_ID.test(id)) throw failed();
      const row = { id };
      if (opts.at !== undefined) {
        if (typeof opts.at !== "string" || !ROW_TIME.test(opts.at)) throw failed();
        row.created_at = opts.at;
      }
      for (const [k, v] of Object.entries(site.storedRow(collection, values))) {
        if (k !== "id" && k !== "created_at") row[k] = v;
      }

      let snap;
      try {
        snap = await ref.get();
      } catch (e) {
        throw new SitesyncError(codeOf(e));
      }
      if (!snap || !snap.metadata || snap.metadata.fromCache !== false) throw new SitesyncError("unavailable");
      let body = {};
      if (snap.exists === true) {
        const d = typeof snap.data === "function" ? snap.data() : undefined;
        if (!isObject(d)) throw failed();
        try {
          body = JSON.parse(JSON.stringify(d));
        } catch {
          throw failed();
        }
        if (!isObject(body)) throw failed();
      } else if (snap.exists !== false) {
        throw failed();
      }

      const list = Object.hasOwn(body, collection) ? body[collection] : [];
      if (!Array.isArray(list)) throw failed();
      const seen = new Set();
      for (const r of list) {
        if (!isObject(r) || typeof r.id !== "string" || !ROW_ID.test(r.id) || seen.has(r.id)) throw failed();
        seen.add(r.id);
      }
      if (seen.has(id)) {
        const held = list.find((r) => r.id === id);
        if (kind !== "state" || JSON.stringify(held) === JSON.stringify(row)) return { row, written: false };
        body[collection] = list.map((r) => (r.id === id ? row : r));
      } else {
        body[collection] = [...list, row];
      }

      const text = JSON.stringify(body);
      if (new TextEncoder().encode(text).length > MAX_DOCUMENT_BYTES) throw new SitesyncError("too_large");
      try {
        await ref.set(JSON.parse(text));
      } catch (e) {
        throw new SitesyncError(codeOf(e));
      }
      return { row, written: true };
    }

    let queue = Promise.resolve();
    return {
      /** The reader's id: the document is `readers/<reader>`. */
      reader,
      write(values = {}, opts = {}) {
        const p = queue.then(() => once(values, opts));
        queue = p.catch(() => {});
        return p;
      },
    };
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
        const r = await env.fetch(new URL(`data/${name}.jsonl${textSuffix()}`, root));
        if (r.ok) rows[name] = parseJsonl(await r.text());
      }),
    );
    const site = new Site(manifest, rows, currentCopy(), root);
    showBuild();
    site.update = watchForUpdate({ site: manifest.site, saves: site._saves });
    return site;
  }

  return { openSite, showBuild, watchForUpdate, currentCopy, hostKind, Site };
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
 * as text, then " · Changes", a link to the build's changelog page, when
 * the page names one.
 */
function lineFor(doc, b) {
  const line = elIn(doc, "p", { class: "sitesync-build sitesync-muted" },
    `Version ${b.label} · commit ${b.commit.slice(0, 12)}`);
  if (b.changelog) line.append(" · ", elIn(doc, "a", { href: b.changelog }, "Changes"));
  return line;
}

/** What the update notice says when a save fails, so the page stays. */
export const SAVE_FAILED_WORDS = "Your unsaved text could not be kept, so this page did not reload. Copy anything you need, then reload the page.";

/**
 * The notice that a newer build exists: its label, as text, an "Update
 * now" button that runs `update` and a "Not now" button that runs
 * `dismiss`. While `update` runs, both buttons wait; when it fails, the
 * notice says so and the reader can try again.
 */
function noticeFor(doc, stamp, update, dismiss) {
  const status = elIn(doc, "p", { class: "sitesync-update-status" });
  let now;
  let later;
  const run = async () => {
    now.disabled = true;
    later.disabled = true;
    status.textContent = "Saving before the update…";
    try {
      await update();
    } catch {
      status.textContent = SAVE_FAILED_WORDS;
      now.disabled = false;
      later.disabled = false;
    }
  };
  now = elIn(doc, "button", { type: "button", class: "sitesync-button", onclick: run }, "Update now");
  later = elIn(doc, "button", { type: "button", onclick: dismiss }, "Not now");
  return elIn(doc, "div", { class: "sitesync-update", role: "status" },
    elIn(doc, "p", {}, `A new version of this page is available: ${stamp.label}.`),
    elIn(doc, "div", { class: "sitesync-update-actions" }, now, later),
    status);
}

/**
 * Keep the text of `field`, such as a textarea, in this tab's
 * sessionStorage under `key`, so a reload for a newer build does not lose
 * it. Calling it puts back text a reload left, when the field is empty,
 * and forgets it. Returns {save, clear}: `save()` stores the field's text
 * now and throws when the browser refuses; `clear()` forgets it, such as
 * after the text is sent. Pass `save` to site.saveBeforeUpdate.
 */
export function keepDraft(field, key, storage = null) {
  const store = () => {
    if (storage) return storage;
    const s = globalThis.sessionStorage;
    if (!s) throw new Error("sitesync: this page cannot keep a draft here");
    return s;
  };
  try {
    const kept = store().getItem(key);
    if (typeof kept === "string" && field.value === "") field.value = kept;
    store().removeItem(key);
  } catch {
    // Nothing to put back where storage is blocked; save() will say so.
  }
  return {
    save() {
      if (field.value === "") store().removeItem(key);
      else store().setItem(key, field.value);
    },
    clear() {
      try {
        store().removeItem(key);
      } catch {
        // Nothing was kept.
      }
    },
  };
}

/** The build line of an opened site, or null for a page without a stamp. */
export function buildLine(site) {
  return site.build ? lineFor(site.env.document, site.build) : null;
}

export const modeWords = MODE_WORDS;

// ---------- The app shell, for a page that opens offline ----------

/**
 * Register the app shell service worker, sitesync-sw.js in the site's folder,
 * which keeps the build the page came from in Cache Storage. A page opts in
 * by calling this; a page that does not registers no worker. The site's
 * build needs sitesync-sw.js, sitesync-shell.json and sitesync-build.json;
 * shared/sitesync-sw.js says what each holds.
 *
 * Resolves to {ok: true, registration, update} once a worker holds a
 * complete build, or {ok: false, reason} when this browser or host cannot
 * keep one, such as a frame with no storage or a build with no stamp. The
 * page still runs online either way. The worker looks for a newer build on
 * each page open; update() asks it to look now and resolves to {ok, version}
 * or {ok: false, error}.
 */
export async function openShell({ site, base = "./", env = {} } = {}) {
  if (typeof site !== "string" || !/^[a-z0-9_-]{1,64}$/.test(site)) throw new Error("sitesync: openShell needs the site's name");
  const e = {
    serviceWorker: globalThis.navigator && globalThis.navigator.serviceWorker,
    secure: globalThis.isSecureContext === true,
    location: () => globalThis.location.href,
    ...env,
  };
  if (!e.secure || !e.serviceWorker) return { ok: false, reason: "this page cannot register a service worker here" };
  const scope = new URL(base, e.location());
  const script = new URL(`sitesync-sw.js?site=${encodeURIComponent(site)}`, scope);
  try {
    const registration = await e.serviceWorker.register(script.href, { scope: scope.href, updateViaCache: "none" });
    const worker = registration.active || registration.waiting || registration.installing;
    if (!registration.active) await shellSettled(worker);
    if (!registration.active) return { ok: false, reason: "the build could not be cached" };
    const update = () =>
      new Promise((ok) => {
        const channel = new MessageChannel();
        channel.port1.onmessage = (m) => ok(m.data);
        registration.active.postMessage("sitesync:update", [channel.port2]);
      });
    return { ok: true, registration, update };
  } catch (err) {
    return { ok: false, reason: `the service worker did not register: ${err && err.message ? err.message : err}` };
  }
}

/** Wait until an installing worker is activated or redundant. */
function shellSettled(worker) {
  return new Promise((ok) => {
    if (!worker) return ok();
    const done = () => ["activated", "redundant"].includes(worker.state) && ok();
    worker.addEventListener("statechange", done);
    done();
  });
}

// ---------- The local store and outbox, for a page that works offline ----------
//
// A page opts in by calling site.openLocal({ account, send }). Pages that do
// not call it open no database and send nothing. A page whose rows name
// files also passes `upload`, and the outbox sends each file before the row
// that names it. The design is
// openspec/changes/archive/2026-12-29-add-offline-sync-contract/design.md, D3 to D5 and D9.

/** An id a host accepts for a row: letters, digits, `_` and `-`, at most 64. */
export const ROW_ID = /^[A-Za-z0-9_-]{1,64}$/;
/** How long the sender waits before each new attempt while the browser says it is online. */
export const RETRY_MS = [250, 1000, 4000];
/** The longest wait between attempts, once RETRY_MS is used up. */
export const MAX_RETRY_MS = 30_000;
/** The object stores of an account's database. */
const LOCAL_STORES = ["rows", "cursors", "outbox", "uploads", "meta"];
const LOCAL_VERSION = 1;

/** A mutation id: 128 random bits as 32 hexadecimal digits, chosen once per write. */
export function mutationId(random = (a) => globalThis.crypto.getRandomValues(a)) {
  return hex(random(new Uint8Array(16)));
}

/** An account's key: the SHA-256 of the host's author id, so no storage name holds the id. */
export async function accountKey(account, subtle = globalThis.crypto.subtle) {
  return hex(new Uint8Array(await subtle.digest("SHA-256", new TextEncoder().encode(String(account)))));
}

/** The prefix of every database and cache name `site` uses on this origin. */
export const localPrefix = (site) => `sitesync:${site}:`;

/**
 * Upload refusals no later attempt can change: the write that names the
 * file is marked refused instead of being tried again.
 */
export const FINAL_UPLOAD_CODES = ["not_granted", "too_large", "not_declared"];

/** A host's reference for an uploaded file: 1 to 256 characters, none of them a control character. */
export function uploadRef(id) {
  const s = typeof id === "number" && Number.isFinite(id) ? String(id) : id;
  return typeof s === "string" && /^[^\u0000-\u001f\u007f]{1,256}$/.test(s) ? s : null;
}

/** What a sign-out may do with the account's unsent writes; see signOut. */
export const SIGN_OUT_CHOICES = ["send", "save", "discard"];

/**
 * The file a sign-out saves: JSON naming the site, when it was saved, and
 * each unsent write with its mutation id, collection, row id, base and
 * fields, and the SHA-256 of each file it names. It names no account, and
 * holds no file's bytes.
 */
export function unsentFile(site, writes, at) {
  const list = writes.map((w) => ({
    mutation: w.mutation,
    collection: w.collection,
    kind: w.kind,
    id: w.id,
    base: w.base ?? null,
    at: w.at,
    fields: plain(w.fields),
    files: plain(w.files || {}),
    refused: Boolean(w.refused),
  }));
  const day = String(at).slice(0, 10).replace(/[^0-9-]/g, "");
  return {
    name: `${site}-unsent-${day || "writes"}.json`,
    type: "application/json",
    text: `${JSON.stringify({ v: 1, site, saved_at: at, writes: list }, null, 2)}\n`,
  };
}

/** Give the reader `file` ({name, type, text}) as a download. */
export function saveFile(file, doc = globalThis.document) {
  if (!doc) throw new Error("sitesync: there is no page to save the file from");
  const url = URL.createObjectURL(new Blob([file.text], { type: file.type }));
  const a = doc.createElement("a");
  a.href = url;
  a.download = file.name;
  a.hidden = true;
  doc.body.append(a);
  a.click();
  a.remove();
  globalThis.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

function idbAsk(r) {
  return new Promise((ok, no) => {
    r.onsuccess = () => ok(r.result);
    r.onerror = () => no(r.error);
  });
}

function idbDone(tx) {
  return new Promise((ok, no) => {
    tx.oncomplete = () => ok();
    tx.onerror = () => no(tx.error);
    tx.onabort = () => no(tx.error || new Error("sitesync: the local transaction stopped"));
  });
}

/**
 * Open `account`'s local store for `site`: the database
 * `sitesync:<site>:<account key>`, with object stores for rows, cursors, the
 * outbox, pending uploads and the schema number. When `schema` differs from
 * the one the database recorded, the cached rows and cursors are dropped and
 * the outbox is kept.
 *
 * `send(write)` delivers one write to the host and resolves to the host's
 * answer: `{ok: true, applied, row}` when the host holds the write, or an
 * answer with `ok` false, such as a refused `state` write, which stays in
 * the outbox marked `refused` and is not sent again until the reader
 * settles it with resolve(). A refusal's `row` is the host's current row,
 * and its `version` is what a new write names as its base. `send` throws when the
 * write may not have arrived, such as a network failure or an answer that
 * never came; the sender then tries again with the same mutation id.
 *
 * `upload`, when given, is an upload handle of the shape `site.use("upload")`
 * gives a page: an object whose `upload(file, { sha256 })` sends one file
 * and resolves to `{ id }`, the host's reference for it. A write whose
 * `files` name a file (see add) is sent only after `upload` has resolved
 * for each of them, with each reference in its field. A failed upload is
 * tried again like a failed send, and the write waits; an upload refused
 * with a code in FINAL_UPLOAD_CODES marks the write refused instead. Each
 * file is held in the database under its SHA-256 until no write in the
 * outbox names it, and a reference once given is not asked for again.
 *
 * Only one tab per account sends at a time, under the Web Lock
 * `sitesync:<site>:<account key>:outbox`, and every tab hears of added,
 * confirmed, refused and settled writes on a BroadcastChannel of the same name. The
 * outbox sends when it opens, when the browser comes online, when the tab
 * becomes visible, and when the page calls flush().
 */
export async function openLocal({ site, schema = 1, account, send, upload = null, env = {} }) {
  if (typeof site !== "string" || site === "") throw new Error("sitesync: openLocal needs the site's name");
  if (typeof account !== "string" || account === "") throw new Error("sitesync: openLocal needs the signed-in account");
  if (typeof send !== "function") throw new Error("sitesync: openLocal needs a send function");
  if (upload !== null && (!upload || typeof upload.upload !== "function")) {
    throw new Error("sitesync: openLocal's upload is an upload handle, with an upload(file) function");
  }
  const e = {
    indexedDB: globalThis.indexedDB,
    locks: globalThis.navigator && globalThis.navigator.locks,
    BroadcastChannel: globalThis.BroadcastChannel,
    subtle: globalThis.crypto && globalThis.crypto.subtle,
    random: (a) => globalThis.crypto.getRandomValues(a),
    online: () => !globalThis.navigator || globalThis.navigator.onLine !== false,
    now: () => new Date().toISOString(),
    wait: (ms) => new Promise((ok) => globalThis.setTimeout(ok, ms)),
    setTimeout: (f, ms) => globalThis.setTimeout(f, ms),
    clearTimeout: (t) => globalThis.clearTimeout(t),
    target: globalThis.window,
    document: globalThis.document,
    caches: globalThis.caches,
    save: (file) => saveFile(file, globalThis.document),
    storage: globalThis.navigator && globalThis.navigator.storage,
    ...env,
  };
  if (!e.indexedDB) throw new Error("sitesync: this browser has no IndexedDB, so the page cannot keep writes offline");
  const key = await accountKey(account, e.subtle);
  const name = `${localPrefix(site)}${key}`;
  const open = e.indexedDB.open(name, LOCAL_VERSION);
  open.onupgradeneeded = () => {
    const db = open.result;
    if (!db.objectStoreNames.contains("rows")) db.createObjectStore("rows", { keyPath: ["collection", "id"] });
    if (!db.objectStoreNames.contains("cursors")) db.createObjectStore("cursors", { keyPath: "collection" });
    if (!db.objectStoreNames.contains("outbox")) db.createObjectStore("outbox", { keyPath: "order", autoIncrement: true });
    if (!db.objectStoreNames.contains("uploads")) db.createObjectStore("uploads", { keyPath: "sha256" });
    if (!db.objectStoreNames.contains("meta")) db.createObjectStore("meta", { keyPath: "key" });
  };
  const db = await idbAsk(open);
  const local = new LocalStore(db, site, name, key, send, upload, e);
  await local._checkSchema(schema);
  local._watch();
  local.flush();
  return local;
}

/** A host row from an answer, as plain values, or null when it has no id a host accepts. */
function hostRow(row) {
  return row && typeof row === "object" && ROW_ID.test(String(row.id)) ? plain(row) : null;
}

/** One account's local store and outbox; made by openLocal. */
class LocalStore {
  constructor(db, site, name, key, send, upload, env) {
    this.db = db;
    this.site = site;
    this.name = name;
    this.accountKey = key;
    this._send = send;
    this._upload = upload;
    this._env = env;
    this._listeners = new Set();
    this._flushing = null;
    this._again = false;
    this._attempt = 0;
    this._timer = null;
    this.closed = false;
    // Another tab deleting or upgrading this database must not wait on this one.
    // A deletion is a sign-out in another tab. Its `signed-out` message may
    // arrive after this event, when the channel is already closed, so say so
    // here; a closed connection hears neither again, so listeners hear it once.
    db.onversionchange = (ev) => {
      if (this.closed) return;
      this.close();
      if (ev && ev.newVersion === null) this._tell({ type: "signed-out", from: "other" });
    };
  }

  _tx(stores, mode = "readonly") {
    if (this.closed) throw new Error("sitesync: this account's local store is closed");
    return this.db.transaction(stores, mode);
  }

  async _checkSchema(schema) {
    const tx = this._tx(LOCAL_STORES, "readwrite");
    const meta = tx.objectStore("meta");
    const had = await idbAsk(meta.get("schema"));
    if (!had || had.value !== schema) {
      tx.objectStore("rows").clear();
      tx.objectStore("cursors").clear();
      meta.put({ key: "schema", value: schema });
    }
    await idbDone(tx);
  }

  _watch() {
    const e = this._env;
    if (e.BroadcastChannel) {
      this._channel = new e.BroadcastChannel(`${this.name}:outbox`);
      this._channel.onmessage = (m) => {
        // Another tab signed this account out and is deleting its database.
        if (m.data && m.data.type === "signed-out") {
          if (this.closed) return;
          this.close();
        }
        this._tell({ ...m.data, from: "other" });
      };
    }
    this._onOnline = () => this.flush();
    this._onVisible = () => {
      if (!e.document || e.document.visibilityState === "visible") this.flush();
    };
    if (e.target && e.target.addEventListener) e.target.addEventListener("online", this._onOnline);
    if (e.document && e.document.addEventListener) e.document.addEventListener("visibilitychange", this._onVisible);
  }

  /** Call `listener(event)` when a write is added, confirmed, refused or settled, here or in another tab. Returns a function that stops it. */
  subscribe(listener) {
    this._listeners.add(listener);
    return () => this._listeners.delete(listener);
  }

  _tell(event) {
    for (const l of this._listeners) {
      try {
        l(event);
      } catch (err) {
        globalThis.queueMicrotask(() => {
          throw err;
        });
      }
    }
  }

  _announce(event) {
    if (this._channel) this._channel.postMessage(event);
    this._tell({ ...event, from: "here" });
  }

  /**
   * Keep one write in the outbox and give it a mutation id. `write` holds
   * `collection`, `kind` ("append" or "state"), `fields`, and for a `state`
   * row its `id` and `base`, the host version the reader saw (null for a new
   * row). An `append` row's id is its mutation id.
   *
   * `files`, when given, maps a field name to a file (a Blob) the row names
   * in that field, such as `{ photo: file }`. Each file is held in the
   * database under its SHA-256, and the field gets the host's reference for
   * it when the outbox sends the row, after the file. It needs openLocal's
   * `upload`. A file larger than MAX_UPLOAD_BYTES is refused with
   * `too_large`, and so is one the browser says it has no room to keep.
   *
   * Resolves to the kept entry, whose `files` maps each field to its file's
   * SHA-256; call flush() to send it.
   */
  async add(write) {
    const w = write || {};
    if (typeof w.collection !== "string" || w.collection === "") throw new Error("sitesync: a write needs its collection");
    if (w.kind !== "append" && w.kind !== "state") throw new Error('sitesync: a write\'s kind is "append" or "state"');
    if (!w.fields || typeof w.fields !== "object" || Array.isArray(w.fields)) throw new Error("sitesync: a write needs its fields");
    const held = await this._holdFiles(w.files, w.fields);
    const mutation = mutationId(this._env.random);
    const id = w.kind === "append" ? mutation : w.id;
    if (typeof id !== "string" || !ROW_ID.test(id)) throw new Error("sitesync: a state write needs an id a host accepts");
    const entry = {
      mutation,
      collection: w.collection,
      kind: w.kind,
      id,
      base: w.kind === "state" ? (w.base ?? null) : null,
      at: typeof w.at === "string" ? w.at : this._env.now(),
      fields: plain(w.fields),
    };
    if (held.length) entry.files = Object.fromEntries(held.map((f) => [f.field, f.sha256]));
    const tx = this._tx(["outbox", "uploads"], "readwrite");
    const uploads = tx.objectStore("uploads");
    // The file and the write that names it join the database together.
    for (const f of held) {
      if (!(await idbAsk(uploads.get(f.sha256)))) uploads.put({ sha256: f.sha256, type: f.type, size: f.size, blob: f.blob, ref: null });
    }
    entry.order = await idbAsk(tx.objectStore("outbox").add(entry));
    await idbDone(tx);
    this._announce({ type: "added", mutation, collection: entry.collection });
    return entry;
  }

  /** Check and hash a write's files before its transaction, which cannot wait on them. */
  async _holdFiles(files, fields) {
    if (files === undefined || files === null) return [];
    if (typeof files !== "object" || Array.isArray(files)) throw new Error("sitesync: a write's files map field names to files");
    const names = Object.keys(files);
    if (names.length === 0) return [];
    if (!this._upload) throw new Error("sitesync: a write that names a file needs openLocal's upload handle");
    const e = this._env;
    const held = [];
    let total = 0;
    for (const field of names) {
      const file = files[field];
      if (!/^[a-z][a-z0-9_]{0,63}$/.test(field)) throw new Error(`sitesync: ${field} is not a field name`);
      if (Object.prototype.hasOwnProperty.call(fields, field)) throw new Error(`sitesync: ${field} is both a field and a file`);
      if (!file || typeof file.arrayBuffer !== "function" || typeof file.size !== "number") throw new Error(`sitesync: the file for ${field} is not a file`);
      if (file.size === 0) throw new Error(`sitesync: the file for ${field} is empty`);
      if (file.size > MAX_UPLOAD_BYTES) throw new SitesyncError("too_large");
      const bytes = await file.arrayBuffer();
      const sha256 = hex(new Uint8Array(await e.subtle.digest("SHA-256", bytes)));
      const type = typeof file.type === "string" ? file.type : "";
      held.push({ field, sha256, type, size: bytes.byteLength, blob: new Blob([bytes], { type }) });
      total += bytes.byteLength;
    }
    // Files take most of the quota: refuse, with the reason, rather than fail later.
    if (e.storage && typeof e.storage.estimate === "function") {
      const { quota, usage } = await e.storage.estimate();
      if (Number.isFinite(quota) && Number.isFinite(usage) && quota - usage < total) throw new SitesyncError("too_large");
    }
    return held;
  }

  /** The files `entry` names that no other write in `left` names; theirs are kept. */
  static _unshared(entry, left) {
    const named = new Set(left.filter((w) => w.order !== entry.order).flatMap((w) => Object.values(w.files || {})));
    return Object.values(entry.files || {}).filter((sha) => !named.has(sha));
  }

  /**
   * The write's fields with each file's host reference, uploading each file
   * that has none yet. Resolves to `{ fields }`, or to `{ refused }` with the
   * answer to keep when an upload was refused for good or the file is gone.
   * Throws when an upload may be tried again.
   */
  async _withUploads(entry) {
    const fields = { ...entry.fields };
    for (const [field, sha256] of Object.entries(entry.files || {})) {
      const rec = await idbAsk(this._tx(["uploads"]).objectStore("uploads").get(sha256));
      // Never send a row naming a file the outbox no longer holds.
      if (!rec) return { refused: { ok: false, upload: "missing", field, sha256 } };
      let ref = rec.ref;
      if (!ref) {
        const file = typeof File === "function" ? new File([rec.blob], sha256, { type: rec.type }) : rec.blob;
        let answer;
        try {
          answer = await this._upload.upload(file, { sha256 });
        } catch (err) {
          const code = err instanceof SitesyncError ? err.code : null;
          if (FINAL_UPLOAD_CODES.includes(code)) return { refused: { ok: false, upload: code, field, sha256 } };
          throw err;
        }
        ref = uploadRef(answer && answer.id);
        // An answer with no reference may not have stored the file: try again.
        if (!ref) throw new Error(`sitesync: the host's answer for ${field} names no file`);
        if (this.closed) throw new Error("sitesync: this account's local store is closed");
        const tx = this._tx(["uploads"], "readwrite");
        const store = tx.objectStore("uploads");
        const now = await idbAsk(store.get(sha256));
        if (now) store.put({ ...now, ref });
        await idbDone(tx);
        this._announce({ type: "uploaded", sha256, field, ref });
      }
      fields[field] = ref;
    }
    return { fields };
  }

  /** Every write in the outbox, oldest first, including refused ones (each has `refused`). */
  async list() {
    return idbAsk(this._tx(["outbox"]).objectStore("outbox").getAll());
  }

  /** The first write still to send, or null. */
  async _next() {
    const all = await this.list();
    return all.find((w) => !w.refused) || null;
  }

  /**
   * Remove a confirmed write from the outbox and keep the host's row for it
   * among the rows read, in one transaction, so the page never finds the
   * write in neither place. A later change to the same `state` row, made
   * before this one was confirmed, named the version this one replaced; it
   * now names the version this one made, so the host does not refuse the
   * reader's own change as a conflict.
   */
  async _confirm(entry, answerRow) {
    const tx = this._tx(["outbox", "rows", "uploads"], "readwrite");
    const outbox = tx.objectStore("outbox");
    // The host holds the files now; keep only those another write still names.
    if (entry.files) {
      for (const sha of LocalStore._unshared(entry, await idbAsk(outbox.getAll()))) tx.objectStore("uploads").delete(sha);
    }
    outbox.delete(entry.order);
    const row = hostRow(answerRow);
    if (row) {
      tx.objectStore("rows").put({ collection: entry.collection, id: String(row.id), row });
      if (entry.kind === "state" && Number.isInteger(row.version)) {
        for (const w of await idbAsk(outbox.getAll())) {
          if (w.order > entry.order && !w.refused && w.kind === "state" && w.collection === entry.collection && w.id === entry.id && w.base === entry.base) {
            outbox.put({ ...w, base: row.version });
          }
        }
      }
    }
    await idbDone(tx);
  }

  /** Mark a write refused and keep the host's current row, which the answer carries, among the rows read. */
  async _refuse(entry, answer) {
    const tx = this._tx(["outbox", "rows"], "readwrite");
    tx.objectStore("outbox").put({ ...entry, refused: plain(answer) || {} });
    const row = hostRow(answer && answer.row);
    if (row) tx.objectStore("rows").put({ collection: entry.collection, id: String(row.id), row });
    await idbDone(tx);
  }

  /** The writes the host refused, oldest first: each keeps the reader's `fields` and the host's answer in `refused`. */
  async conflicts() {
    return (await this.list()).filter((w) => w.refused);
  }

  /**
   * Settle a refused write. "mine" sends the reader's fields again as a new
   * write, with a new mutation id, against the version of the host's row the
   * refusal returned (`refused.row.version`, or none when it returned no
   * row). "discard" drops the reader's version; the host's row is already
   * among the rows read. Both remove the refused write in the same
   * transaction. Resolves to the new write for "mine", or null; null too
   * when no refused write has that mutation id, as when another tab settled
   * it first. Call flush() to send the new write.
   */
  async resolve(mutation, choice) {
    if (choice !== "mine" && choice !== "discard") throw new Error('sitesync: a refused write is settled with "mine" or "discard"');
    const tx = this._tx(["outbox", "uploads"], "readwrite");
    const outbox = tx.objectStore("outbox");
    const all = await idbAsk(outbox.getAll());
    const entry = all.find((w) => w.refused && w.mutation === mutation);
    let again = null;
    if (entry) {
      outbox.delete(entry.order);
      if (choice === "discard" && entry.files) {
        for (const sha of LocalStore._unshared(entry, all)) tx.objectStore("uploads").delete(sha);
      }
      if (choice === "mine") {
        const row = hostRow(entry.refused.row);
        const next = mutationId(this._env.random);
        again = {
          mutation: next,
          collection: entry.collection,
          kind: entry.kind,
          id: entry.kind === "append" ? next : entry.id,
          base: entry.kind === "state" && row && Number.isInteger(row.version) ? row.version : null,
          at: this._env.now(),
          fields: entry.fields,
        };
        if (entry.files) again.files = entry.files;
        again.order = await idbAsk(outbox.add(again));
      }
    }
    await idbDone(tx);
    if (!entry) return null;
    this._announce({ type: "resolved", mutation, choice, collection: entry.collection });
    if (again) this._announce({ type: "added", mutation: again.mutation, collection: again.collection });
    return again;
  }

  /**
   * Send the outbox, oldest first, while the browser is online. Resolves
   * once the outbox is empty of writes to send, or the sender stopped
   * because the browser is offline or the host did not answer, in which
   * case it tries again later. Resolves to the number of writes left to
   * send.
   */
  flush() {
    if (this.closed) return Promise.resolve(0);
    if (this._flushing) {
      this._again = true;
      return this._flushing;
    }
    this._flushing = (async () => {
      try {
        do {
          this._again = false;
          await this._sendUnderLock();
        } while (this._again && !this.closed);
        return this.closed ? 0 : (await this.list()).filter((w) => !w.refused).length;
      } finally {
        this._flushing = null;
      }
    })();
    return this._flushing;
  }

  async _sendUnderLock() {
    if (!this._env.online()) return;
    // Where Web Locks are missing, two tabs may both send; the host applies
    // each mutation id once, so a repeat is harmless.
    await this._underLock(() => this._sendAll());
  }

  /** Run `f` while holding this account's outbox lock, so no tab of the account sends meanwhile. */
  async _underLock(f) {
    const e = this._env;
    if (e.locks && typeof e.locks.request === "function") return e.locks.request(`${this.name}:outbox`, f);
    return f();
  }

  /**
   * Sign this account out on this device. The outbox's writes, refused ones
   * included, are dealt with as `unsent` says: "send" sends them first,
   * "save" hands them to `save(file)` first, and "discard" drops them. Then
   * the account's database and every cache named for its key are deleted,
   * and the account's other tabs close their stores. Other accounts' and
   * other sites' databases and caches on the origin are left alone, and so
   * are the app shell's caches, which hold no account data.
   *
   * With writes left and no `unsent`, or after "send" when some could not
   * be sent, nothing is deleted: it resolves to `{signedOut: false, unsent}`
   * with the writes left, so the page can offer the reader the choice.
   * Otherwise it resolves to `{signedOut: true, saved}`, where `saved` is
   * the file given to `save`, or null. `file` is `{name, type, text}`: JSON
   * naming the site and each write with its mutation id. `save` defaults to
   * giving the reader the file as a download. The outbox is read and the
   * database deleted under the outbox lock, so no tab sends a write while it
   * is being saved or dropped.
   */
  async signOut({ unsent, save } = {}) {
    if (this.closed) throw new Error("sitesync: this account's local store is closed");
    if (unsent !== undefined && !SIGN_OUT_CHOICES.includes(unsent)) throw new Error('sitesync: unsent writes are dealt with by "send", "save" or "discard"');
    if (save !== undefined && typeof save !== "function") throw new Error("sitesync: save must be a function");
    if (unsent === "send") await this.flush();
    return this._underLock(async () => {
      if (this.closed) throw new Error("sitesync: this account's local store was closed while signing out");
      const left = await this.list();
      if (left.length && (unsent === undefined || unsent === "send")) return { signedOut: false, unsent: left };
      let saved = null;
      if (left.length && unsent === "save") {
        saved = unsentFile(this.site, left, this._env.now());
        await (save || this._env.save)(saved);
      }
      this._announce({ type: "signed-out" });
      this.close();
      await this._deleteLocal();
      return { signedOut: true, saved };
    });
  }

  /** Delete this account's database and the caches named for it: `sitesync:<site>:<key>` and names under it. */
  async _deleteLocal() {
    const e = this._env;
    await new Promise((ok, no) => {
      const r = e.indexedDB.deleteDatabase(this.name);
      r.onsuccess = () => ok();
      r.onerror = () => no(r.error);
    });
    if (!e.caches) return;
    for (const n of await e.caches.keys()) {
      if (n === this.name || n.startsWith(`${this.name}:`)) await e.caches.delete(n);
    }
  }

  async _sendAll() {
    const e = this._env;
    for (;;) {
      if (this.closed || !e.online()) return;
      // Read the outbox again under the lock: another tab may have sent it.
      const entry = await this._next();
      if (!entry) return;
      let answer;
      try {
        // Each file the row names goes first; the row waits until the host holds them all.
        const ready = await this._withUploads(entry);
        if (ready.refused) {
          if (this.closed) return;
          this._attempt = 0;
          await this._refuse(entry, ready.refused);
          this._announce({ type: "refused", mutation: entry.mutation, collection: entry.collection, answer: ready.refused });
          continue;
        }
        answer = await this._send({
          collection: entry.collection,
          kind: entry.kind,
          mutation: entry.mutation,
          id: entry.id,
          base: entry.base,
          at: entry.at,
          fields: ready.fields,
        });
      } catch {
        // The write or one of its files may or may not have arrived. Try
        // again with the same mutation id and the same SHA-256: soon while
        // there are retries left, later after that.
        const ms = RETRY_MS[this._attempt];
        this._attempt++;
        if (ms !== undefined && e.online()) {
          await e.wait(ms);
          continue;
        }
        this._later();
        return;
      }
      this._attempt = 0;
      // Closed meanwhile: the write stays, and the next sender's repeat is answered as applied.
      if (this.closed) return;
      if (answer && answer.ok === true) {
        await this._confirm(entry, answer.row);
        this._announce({ type: "sent", mutation: entry.mutation, collection: entry.collection, row: plain(answer.row) });
      } else {
        await this._refuse(entry, answer);
        this._announce({ type: "refused", mutation: entry.mutation, collection: entry.collection, answer: plain(answer) });
      }
    }
  }

  _later() {
    const e = this._env;
    if (this._timer !== null) e.clearTimeout(this._timer);
    const extra = this._attempt - RETRY_MS.length;
    const ms = Math.min(MAX_RETRY_MS, RETRY_MS[RETRY_MS.length - 1] * 2 ** Math.max(1, extra));
    this._timer = e.setTimeout(() => {
      this._timer = null;
      this.flush();
    }, ms);
  }

  /**
   * Read `collection`'s rows that changed after the stored cursor into the
   * local store, page by page, and resolve to what was read: `from`, the
   * cursor the first read presented; `ids`, the ids read, in the host's
   * order; `cursor`, the cursor after them; and `reread`, the refused cursor
   * when the host no longer knew it, or null. When the store closes during
   * the read, as at sign-out, it stops after the last page it stored and
   * resolves with `closed: true`.
   *
   * `read({ collection, after, limit })` asks the host for one page; `after`
   * is null for the first read. It resolves to `{ rows, cursor, more }`, or
   * to `{ stale: true }` when the host refused the cursor because it names
   * another store. The module never reads or makes a cursor; it keeps the
   * host's. A refused cursor starts the collection again from the start: the
   * first page from the start replaces the collection's rows, in the same
   * transaction as its cursor, so a read cut short leaves rows and cursor
   * that agree, and the next catch-up goes on from there. `read` throws when
   * the host did not answer; the rows and cursor stay as the last complete
   * page left them.
   */
  async catchUp(collection, read, { limit = 100 } = {}) {
    if (typeof collection !== "string" || collection === "") throw new Error("sitesync: catchUp needs a collection");
    if (typeof read !== "function") throw new Error("sitesync: catchUp needs a read function");
    if (this.closed) return { from: null, ids: [], cursor: null, reread: null, closed: true };
    const from = await this.cursor(collection);
    let after = from;
    let reread = null;
    let replace = false;
    const ids = [];
    for (;;) {
      const page = await read({ collection, after, limit });
      if (this.closed) return { from, ids, cursor: after, reread, closed: true };
      if (page && page.stale === true) {
        // A cursor from another store: read again from the start, once.
        if (after === null || reread !== null) throw new Error(`sitesync: the host refused every cursor for ${collection}`);
        reread = after;
        after = null;
        replace = true;
        ids.length = 0;
        continue;
      }
      if (!page || !Array.isArray(page.rows) || typeof page.cursor !== "string" || page.cursor === "") {
        throw new Error(`sitesync: the host's answer for ${collection} has no rows and cursor`);
      }
      const rows = page.rows.map(hostRow).filter(Boolean);
      await this._putPage(collection, rows, page.cursor, replace);
      replace = false;
      for (const r of rows) ids.push(String(r.id));
      after = page.cursor;
      if (!page.more) break;
    }
    return { from, ids, cursor: after, reread };
  }

  async _putPage(collection, rows, cursor, replace) {
    const tx = this._tx(["rows", "cursors"], "readwrite");
    const store = tx.objectStore("rows");
    if (replace) store.delete(IDBKeyRange.bound([collection], [collection, []]));
    for (const row of rows) store.put({ collection, id: String(row.id), row });
    tx.objectStore("cursors").put({ collection, cursor });
    await idbDone(tx);
  }

  /** The rows this account last read of `collection`, as the page stored them. */
  async rows(collection) {
    const all = await idbAsk(this._tx(["rows"]).objectStore("rows").getAll(IDBKeyRange.bound([collection], [collection, []])));
    return all.map((r) => r.row);
  }

  /** Store rows read from the host and the cursor after them, in one transaction. */
  async putRows(collection, rows, cursor) {
    const tx = this._tx(["rows", "cursors"], "readwrite");
    const store = tx.objectStore("rows");
    for (const row of rows) store.put({ collection, id: String(row.id), row: plain(row) });
    if (cursor !== undefined) tx.objectStore("cursors").put({ collection, cursor });
    await idbDone(tx);
  }

  /** Drop the rows and cursor of `collection`, as when the host refused the cursor. */
  async dropRows(collection) {
    const tx = this._tx(["rows", "cursors"], "readwrite");
    tx.objectStore("rows").delete(IDBKeyRange.bound([collection], [collection, []]));
    tx.objectStore("cursors").delete(collection);
    await idbDone(tx);
  }

  /** The cursor after the rows last read of `collection`, or null. */
  async cursor(collection) {
    const c = await idbAsk(this._tx(["cursors"]).objectStore("cursors").get(collection));
    return c ? c.cursor : null;
  }

  /** Stop sending and listening, and close the database. The outbox stays. */
  close() {
    if (this.closed) return;
    this.closed = true;
    const e = this._env;
    if (this._timer !== null) e.clearTimeout(this._timer);
    if (this._channel) this._channel.close();
    if (e.target && e.target.removeEventListener) e.target.removeEventListener("online", this._onOnline);
    if (e.document && e.document.removeEventListener) e.document.removeEventListener("visibilitychange", this._onVisible);
    this.db.close();
  }
}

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
    window: globalThis.window,
    reload: () => globalThis.location.reload(),
  });
  return browser;
}

/** Open the site this page belongs to; see createSitesync. */
export function openSite(base = "./") {
  return inBrowser().openSite(base);
}

/**
 * Show the build line on a page that opens no site, such as a page that
 * keeps no rows; see createSitesync. A page that opens a site gets the
 * line from openSite.
 */
export function showBuild() {
  return inBrowser().showBuild();
}

/** The copy this page is, from <meta name="sitesync-copy">; "pages" if absent. */
export function currentCopy() {
  return inBrowser().currentCopy();
}

/** The host this build was made for, from <meta name="sitesync-host">; "static" if absent. */
export function hostKind() {
  return inBrowser().hostKind();
}
