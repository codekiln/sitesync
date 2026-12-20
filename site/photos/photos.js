// The photos demo. Shows each photo row with the shared sitesync module, and
// on a copy that uses the upload feature, lets the reader add one.
// Captions are inserted as text only; an image value becomes only an img source.

import { openSite, el, fallback, featureFallback, modelTable, timeElement } from "../shared/sitesync.js";

const $ = (id) => document.getElementById(id);

const state = {
  site: null,
  upload: null,
  // Rows added on this page. No host store is wired to this demo yet, so
  // they last until the page reloads.
  local: [],
};

async function card(row) {
  const site = state.site;
  const src = await site.imageSource(row.photo, state.upload);
  const caption = row.caption || "";
  const fig = el("figure", {});
  if (src) fig.append(el("img", { src, alt: caption || "A photo a reader shared", loading: "lazy" }));
  else fig.append(el("p", { class: "sitesync-muted" }, "This photo cannot be shown on this copy."));
  fig.append(el("figcaption", {},
    caption ? el("span", {}, caption) : null,
    el("br"),
    el("span", { class: "meta" }, `${row.author_name || "someone"}, ${site.origin(row)}, `, timeElement(row.created_at))));
  return el("li", {}, fig);
}

async function render() {
  const rows = [...state.site.rows("photos"), ...state.local];
  $("photos").replaceChildren(...(await Promise.all(rows.map(card))));
}

async function add(event) {
  event.preventDefault();
  const file = $("add-file").files[0];
  if (!file) return;
  const status = $("add-status");
  if (file.size > state.site.manifest.collections.photos.fields.photo.max_bytes) {
    status.textContent = "That file is larger than 1 MiB.";
    return;
  }
  status.textContent = "Uploading...";
  try {
    const { id } = await state.upload.upload(file);
    state.local.push({
      id: `local:${Date.now()}`,
      host: state.site.copy,
      photo: id,
      caption: $("add-caption").value.trim(),
      author_name: "you",
      created_at: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
    });
    $("add").reset();
    status.textContent = "";
    await render();
  } catch (e) {
    $("add-note").replaceChildren(featureFallback(state.site, "upload", { code: e.code }));
    status.textContent = "";
  }
}

async function main() {
  let site;
  try {
    site = await openSite();
  } catch (e) {
    const p = $("load-error");
    p.textContent = `The photos could not load: ${e.message}`;
    p.hidden = false;
    return;
  }
  state.site = site;
  $("model").replaceChildren(modelTable(site));

  const note = fallback(site, "photos");
  if (note) {
    $("add-note").replaceChildren(note);
  } else {
    const { handle, code } = await site.use("upload");
    if (handle) {
      state.upload = handle;
      $("add").hidden = false;
      $("add").addEventListener("submit", add);
    } else {
      $("add-note").replaceChildren(featureFallback(site, "upload", { code }));
    }
  }
  await render();
}

main();
