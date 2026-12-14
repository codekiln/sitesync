// The browser side of a sitesync site.
//
// A page imports this module, opens its site, and asks two questions:
// which rows does git hold for a collection, and what can a reader do with
// that collection on the copy this page is running on? The answers come from
// the site's sitesync.json and data/<collection>.jsonl, the same files the
// sitesync CLI checks.
//
// Row text is always inserted as text (textContent), never as markup.

/** The copy this page is, from <meta name="sitesync-copy">; "pages" if absent. */
export function currentCopy() {
  const m = document.querySelector('meta[name="sitesync-copy"]');
  return (m && m.content) || "pages";
}

/** Where `form` access sends a reader: <meta name="sitesync-forms">, a GitHub "issues/new" URL. */
function formsBase() {
  const m = document.querySelector('meta[name="sitesync-forms"]');
  return m ? m.content : "";
}

/** Where another copy lives, from <meta name="sitesync-copy-address" content="claude https://...">. */
function copyAddresses() {
  const out = {};
  for (const m of document.querySelectorAll('meta[name="sitesync-copy-address"]')) {
    const [copy, url] = m.content.split(/\s+/, 2);
    if (copy && url && /^https:\/\//.test(url)) out[copy] = url;
  }
  return out;
}

function parseJsonl(text) {
  return text
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line) => JSON.parse(line));
}

/**
 * Open the site in `base` (default: the page's folder). Reads sitesync.json
 * and every rows file for a collection that reaches git.
 */
export async function openSite(base = "./") {
  const res = await fetch(new URL("sitesync.json", new URL(base, location.href)));
  if (!res.ok) throw new Error(`sitesync.json: ${res.status}`);
  const manifest = await res.json();
  const rows = {};
  await Promise.all(
    Object.entries(manifest.collections).map(async ([name, col]) => {
      rows[name] = [];
      if (col.reach !== "git") return;
      const r = await fetch(new URL(`data/${name}.jsonl`, new URL(base, location.href)));
      if (r.ok) rows[name] = parseJsonl(await r.text());
    }),
  );
  return new Site(manifest, rows, currentCopy());
}

export class Site {
  constructor(manifest, rows, copy) {
    this.manifest = manifest;
    this.copy = copy;
    this.addresses = copyAddresses();
    this._rows = rows;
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

  /** Where a row came from, in words. */
  origin(row) {
    if (row.host === "git") return "written in git";
    if (row.host === this.copy) return "from this copy";
    return `from the ${row.host} copy`;
  }
}

const MODE_WORDS = {
  write: "Readers write here.",
  form: "Readers send rows through a GitHub issue form.",
  link: "Readers are sent to another copy.",
  none: "Readers cannot use this here.",
};

function el(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") e.className = v;
    else e.setAttribute(k, v);
  }
  for (const c of children) e.append(c);
  return e;
}

/**
 * Render what a reader can do with `collection` on this copy, in place of a
 * control that writes: a note for `write` is the caller's job. Returns the
 * element, or null for `write`.
 * `values` fills in the issue form's fields for `form`.
 */
export function fallback(site, collection, values = {}) {
  const a = site.access(collection);
  const box = el("div", { class: `sitesync-fallback sitesync-${a.mode}` });
  if (a.mode === "write") return null;
  if (a.mode === "form") {
    const url = site.formUrl(collection, values);
    box.append(el("p", {}, "This copy cannot store a row, so it opens a GitHub issue form. "
      + "A pull later brings the row into git, and the next publish shows it on every copy."));
    if (url) box.append(el("a", { class: "sitesync-button", href: url, target: "_blank", rel: "noopener" }, "Open the issue form"));
    else box.append(el("p", {}, "No issue form address is set for this copy."));
  } else if (a.mode === "link") {
    box.append(el("p", {}, a.reason));
    if (a.address) box.append(el("a", { class: "sitesync-button", href: a.address, rel: "noopener" }, `Open the ${a.to} copy`));
    else box.append(el("p", { class: "sitesync-muted" }, `No ${a.to} copy of this demo is published here. See "Make your own copy" in the docs.`));
  } else {
    box.append(el("p", {}, a.reason));
  }
  return box;
}

/**
 * A table of every collection and what a reader can do with it on every copy,
 * with this copy's column marked. This is the manifest, shown.
 */
export function modelTable(site) {
  const copies = site.manifest.copies;
  const head = el("tr", {}, el("th", { scope: "col" }, "Collection"),
    ...copies.map((c) => el("th", { scope: "col", class: c === site.copy ? "sitesync-here" : "" },
      c === site.copy ? `${c} (this copy)` : c)));
  const body = Object.entries(site.manifest.collections).map(([name, col]) => {
    const cells = copies.map((c) => {
      const a = site.access(name, c);
      const word = a.mode === "form" ? `form (${a.template})` : a.mode === "link" ? `link to ${a.to}` : a.mode;
      const td = el("td", { class: c === site.copy ? "sitesync-here" : "" }, el("strong", {}, word));
      if (a.reason) td.append(el("br"), el("span", { class: "sitesync-muted" }, a.reason));
      return td;
    });
    const kept = col.reach === "git" ? "kept in git" : "kept on its host";
    return el("tr", {}, el("th", { scope: "row" }, name, el("br"),
      el("span", { class: "sitesync-muted" }, `${col.kind}, ${kept}`)), ...cells);
  });
  return el("table", { class: "sitesync-model" }, el("thead", {}, head), el("tbody", {}, ...body));
}

export const modeWords = MODE_WORDS;
