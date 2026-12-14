// The document editor demo: the starting text from `blocks`, every row of
// `edits` applied in time order, and `comments` beside their block.
// Row text is always inserted with textContent, never as markup.

import { openSite, fallback, modelTable } from "../shared/sitesync.js";

const $ = (id) => document.getElementById(id);

function el(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") e.className = v;
    else if (k === "text") e.textContent = v;
    else if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (v === true) e.setAttribute(k, "");
    else if (v !== false && v != null) e.setAttribute(k, v);
  }
  for (const c of children) if (c != null) e.append(c);
  return e;
}

const when = new Intl.DateTimeFormat("en-GB", {
  day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", hourCycle: "h23", timeZone: "UTC",
});

function timeEl(iso) {
  if (!iso) return null;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  return el("time", { datetime: iso, text: `${when.format(d)} UTC` });
}

const OP_WORDS = { replace: "Replaced", remove: "Removed", "insert-after": "Inserted" };

let site;
let view = "edited";
let localEdits = [];
let localComments = [];
let localCount = 0;
let open = null; // {block, kind: "edit" | "comment"}

/** A row this copy writes itself. The shared module has no store yet, so the row lives in this page only. */
function localRow(fields) {
  localCount += 1;
  const host = site.copy;
  return {
    ...fields,
    id: `${host}:local-${localCount}`,
    host,
    host_id: `local-${localCount}`,
    author_name: "you",
    created_at: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
    unsaved: true,
  };
}

/** The document after every edit, in time order, plus the edits that could not apply. */
function applyEdits(blockRows, editRows) {
  const list = [...blockRows]
    .sort((a, b) => (a.order ?? 0) - (b.order ?? 0) || a.block.localeCompare(b.block))
    .map((r) => ({ id: r.block, kind: r.kind, original: r.text, text: r.text, removed: false, inserted: null, history: [] }));
  const skipped = [];
  for (const e of editRows) {
    const i = list.findIndex((b) => b.id === e.block);
    if (i < 0) { skipped.push([e, `block ${e.block} does not exist`]); continue; }
    const b = list[i];
    if (b.removed) { skipped.push([e, `block ${e.block} was removed by an earlier edit`]); continue; }
    if (e.op === "replace") {
      if (typeof e.text !== "string" || e.text.trim() === "") { skipped.push([e, "a replace needs text"]); continue; }
      b.history.push({ edit: e, before: b.text });
      b.text = e.text;
    } else if (e.op === "remove") {
      b.history.push({ edit: e, before: b.text });
      b.removed = true;
    } else if (e.op === "insert-after") {
      if (!e.new_block) { skipped.push([e, "an insert needs a new block id"]); continue; }
      if (list.some((x) => x.id === e.new_block)) { skipped.push([e, `block ${e.new_block} already exists`]); continue; }
      if (typeof e.text !== "string" || e.text.trim() === "") { skipped.push([e, "an insert needs text"]); continue; }
      const kind = b.kind === "heading" ? "paragraph" : b.kind;
      list.splice(i + 1, 0, { id: e.new_block, kind, original: null, text: e.text, removed: false, inserted: e, history: [] });
    } else {
      skipped.push([e, `unknown operation ${e.op}`]);
    }
  }
  return { list, skipped };
}

function nextBlockId(list) {
  let n = 0;
  for (const b of list) n = Math.max(n, Number(b.id.slice(1)) || 0);
  return `b${n + 1}`;
}

function originPill(row) {
  const label = row.unsaved ? "this page only, not saved" : site.origin(row);
  return el("span", { class: "origin", text: label });
}

/** Who made a change, on which copy, and when. */
function byline(verb, row) {
  return el("p", { class: "doc-byline" },
    `${verb} by ${row.author_name || "a reader"} `, originPill(row), " ", timeEl(row.created_at));
}

/**
 * What a reader does to send a row of `collection` on this copy. For `form`
 * this is a link to the prefilled issue form named `label`; for `write` a
 * button that calls `save`; otherwise the shared fallback with its reason.
 */
function sendControl(collection, values, label, save) {
  const a = site.access(collection);
  if (a.mode === "write") return el("button", { type: "button", onclick: save }, label);
  if (a.mode === "form") {
    const url = site.formUrl(collection, values);
    const box = el("div", { class: "sitesync-fallback sitesync-form" },
      el("p", { text: "This copy cannot store a row, so it opens a GitHub issue form with your suggestion filled in. A pull later brings the row into git, and the next publish shows it on every copy." }));
    if (url) box.append(el("a", { class: "sitesync-button", href: url, target: "_blank", rel: "noopener", text: label }));
    else box.append(el("p", { text: "No issue form address is set for this copy." }));
    return box;
  }
  return fallback(site, collection, values);
}

function textTag(kind) {
  return kind === "heading" ? "h2" : "p";
}

function renderText(b) {
  const node = el(textTag(b.kind), { class: `doc-text doc-${b.kind}` });
  if (view === "original") {
    node.textContent = b.original;
  } else if (view === "changes") {
    if (b.inserted) node.append(el("ins", { text: b.text }));
    else if (b.removed) node.append(el("del", { text: b.text }));
    else if (b.history.length) {
      node.append(el("del", { text: b.original }), " ", el("ins", { text: b.text }));
    } else node.textContent = b.text;
  } else {
    node.textContent = b.text;
  }
  return node;
}

function renderHistory(b) {
  const n = b.history.length + (b.inserted ? 1 : 0);
  if (!n) return null;
  const ol = el("ol", { class: "doc-history" });
  if (b.inserted) {
    ol.append(el("li", {}, byline("Inserted", b.inserted), el("p", { class: "doc-was", text: b.inserted.text })));
  } else {
    ol.append(el("li", {}, el("p", { class: "doc-byline" }, "Original ", el("span", { class: "origin", text: "written in git" })),
      el("p", { class: "doc-was", text: b.original })));
  }
  for (const h of b.history) {
    const li = el("li", {}, byline(OP_WORDS[h.edit.op] || h.edit.op, h.edit));
    if (h.edit.op === "replace") li.append(el("p", { class: "doc-was", text: h.edit.text }));
    ol.append(li);
  }
  return el("details", { class: "doc-details" },
    el("summary", { text: `History of this block (${n} ${n === 1 ? "change" : "changes"})` }), ol);
}

function closeEditor(focusBlock) {
  open = null;
  render();
  if (focusBlock) document.querySelector(`[data-block="${focusBlock}"] .doc-edit-button`)?.focus();
}

function renderEditor(b, list) {
  const wrap = el("div", { class: "doc-editor", role: "group", "aria-label": `Suggest an edit to block ${b.id}` });
  const opName = `op-${b.id}`;
  const ops = el("fieldset", { class: "doc-ops" }, el("legend", { text: "Suggest" }));
  const area = el("textarea", { class: `doc-input doc-${b.kind}`, rows: "3", "aria-label": "Block text", maxlength: "4000" });
  area.value = b.text;
  const action = el("div", { class: "doc-action" });
  const newId = nextBlockId(list);
  let op = "replace";

  const update = () => {
    const text = area.value;
    area.disabled = op === "remove";
    let values;
    let label;
    if (op === "replace") { values = { block: b.id, op, text }; label = "Suggest this edit"; }
    else if (op === "insert-after") { values = { block: b.id, op, new_block: newId, text }; label = "Suggest this new block"; }
    else { values = { block: b.id, op }; label = "Suggest removing this block"; }
    action.replaceChildren();
    if (op !== "remove" && text.trim() === "") {
      action.append(el("p", { class: "sitesync-muted", text: "Write the text first." }));
    } else if (op === "replace" && text === b.text) {
      action.append(el("p", { class: "sitesync-muted", text: "Change the text to suggest an edit." }));
    } else {
      action.append(sendControl("edits", values, label, () => {
        localEdits.push(localRow(values));
        closeEditor(b.id);
      }));
    }
  };

  for (const [value, words] of [["replace", "Replace this block's text"], ["insert-after", `Insert a new block after it (${newId})`], ["remove", "Remove this block"]]) {
    const input = el("input", { type: "radio", name: opName, value, checked: value === op });
    input.addEventListener("change", () => {
      op = value;
      area.value = op === "insert-after" ? "" : b.text;
      update();
      if (op !== "remove") area.focus();
    });
    ops.append(el("label", {}, input, ` ${words}`));
  }
  area.addEventListener("input", update);
  wrap.addEventListener("keydown", (ev) => { if (ev.key === "Escape") closeEditor(b.id); });
  wrap.append(area, ops, action,
    el("button", { type: "button", class: "doc-secondary", onclick: () => closeEditor(b.id) }, "Cancel"));
  update();
  queueMicrotask(() => area.focus());
  return wrap;
}

function renderCommentForm(b) {
  const area = el("textarea", { rows: "3", "aria-label": `Comment on block ${b.id}`, maxlength: "2000" });
  const action = el("div", { class: "doc-action" });
  const update = () => {
    action.replaceChildren();
    const text = area.value;
    if (text.trim() === "") { action.append(el("p", { class: "sitesync-muted", text: "Write a comment first." })); return; }
    action.append(sendControl("comments", { block: b.id, text }, "Send this comment", () => {
      localComments.push(localRow({ block: b.id, text }));
      open = null;
      render();
    }));
  };
  area.addEventListener("input", update);
  const wrap = el("div", { class: "doc-comment-form" }, area, action,
    el("button", { type: "button", class: "doc-secondary", onclick: () => { open = null; render(); } }, "Cancel"));
  wrap.addEventListener("keydown", (ev) => { if (ev.key === "Escape") { open = null; render(); } });
  update();
  queueMicrotask(() => area.focus());
  return wrap;
}

function renderComment(c) {
  return el("li", { class: "doc-comment" }, byline("Comment", c), el("p", { text: c.text }));
}

function render() {
  const edits = [...site.rows("edits"), ...localEdits];
  const comments = [...site.rows("comments"), ...localComments];
  const { list, skipped } = applyEdits(site.rows("blocks"), edits);
  const shown = list.filter((b) => (view === "original" ? !b.inserted : view === "changes" || !b.removed));
  const shownIds = new Set(shown.map((b) => b.id));
  const editable = view !== "original";

  const doc = $("doc");
  doc.replaceChildren();
  for (const b of shown) {
    const changed = b.history.length > 0 || b.inserted;
    const section = el("section", {
      class: `doc-block${changed && editable ? " doc-changed" : ""}${b.removed ? " doc-removed" : ""}`,
      "data-block": b.id,
      "aria-label": `Block ${b.id}`,
    });
    const body = el("div", { class: "doc-body" });
    const isOpen = open && open.block === b.id;
    if (isOpen && open.kind === "edit") {
      body.append(renderEditor(b, list));
    } else {
      const text = renderText(b);
      if (editable && !b.removed) {
        text.classList.add("doc-clickable");
        text.addEventListener("click", () => { open = { block: b.id, kind: "edit" }; render(); });
      }
      body.append(text);
    }
    if (editable && changed) {
      const last = b.history.length ? b.history[b.history.length - 1].edit : b.inserted;
      body.append(byline(OP_WORDS[last.op] || last.op, last));
      body.append(renderHistory(b));
    }
    if (editable && !b.removed && !isOpen) {
      body.append(el("div", { class: "doc-tools" },
        el("button", { type: "button", class: "doc-secondary doc-edit-button", "aria-label": `Edit block ${b.id}`, onclick: () => { open = { block: b.id, kind: "edit" }; render(); } }, "Edit"),
        el("button", { type: "button", class: "doc-secondary doc-comment-button", "aria-label": `Comment on block ${b.id}`, onclick: () => { open = { block: b.id, kind: "comment" }; render(); } }, "Comment")));
    }
    const margin = el("div", { class: "doc-margin" });
    const mine = comments.filter((c) => c.block === b.id);
    if (mine.length) margin.append(el("ul", { class: "doc-comments", "aria-label": `Comments on block ${b.id}` }, ...mine.map(renderComment)));
    if (isOpen && open.kind === "comment") margin.append(renderCommentForm(b));
    section.append(body, margin);
    doc.append(section);
  }

  $("skipped").hidden = skipped.length === 0;
  $("skipped-list").replaceChildren(...skipped.map(([e, why]) =>
    el("li", {}, byline(OP_WORDS[e.op] || e.op, e), el("p", { text: `Not applied: ${why}.` }))));

  const orphans = comments.filter((c) => !shownIds.has(c.block));
  $("orphans").hidden = orphans.length === 0;
  $("orphan-list").replaceChildren(...orphans.map((c) => {
    const li = renderComment(c);
    li.prepend(el("p", { class: "sitesync-muted", text: `On block ${c.block}` }));
    return li;
  }));

  const nEdits = edits.length - skipped.length;
  $("status").textContent = view === "original"
    ? `Showing the original text written in git, without the ${nEdits} suggested edits.`
    : `Showing the text with ${nEdits} suggested ${nEdits === 1 ? "edit" : "edits"} applied in the order they were made.`;
}

function renderCursors() {
  const box = $("cursors");
  const a = site.access("cursors");
  if (a.mode === "write") {
    box.append(el("p", { class: "sitesync-muted", text: "No one else has this document open." }));
  } else {
    box.append(fallback(site, "cursors"));
  }
}

async function main() {
  try {
    site = await openSite();
  } catch (err) {
    $("status").textContent = `The document could not be loaded: ${err.message}`;
    return;
  }
  for (const input of document.querySelectorAll('input[name="view"]')) {
    input.addEventListener("change", () => { view = input.value; open = null; render(); });
  }
  renderCursors();
  $("model").append(modelTable(site));
  render();
}

main();
