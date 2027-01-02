// The synthetic page the browser cases open on sitesync-fake-sync-host.
//
// It reads git's rows with the browser module's openSite, and opens the
// signed-in account's local store with site.openLocal. Each message the
// reader writes goes into that store's outbox, which sends it to the fake
// host. The page reads the host's rows after the stored cursor with the
// store's catchUp, so a reopened tab presents its old cursor and an offline
// tab shows what it read last. A channel setting is a `state` row that goes
// through the same outbox, against the host version the page last read; a
// setting the host refuses stays in the outbox and shows in the conflict
// view, where the reader keeps their own or the host's. The page keeps the
// signed-in account per tab. It opts in to the app shell service worker
// with site.openShell(), so it opens offline from the build it last loaded.
// Signing out deletes the account's local store with the store's signOut,
// after offering to send or save the account's unsent writes.
//
// What the outbox cases (tests/browser/outbox.mjs) read from the page: after
// a write, `data-state` on the body is "sent" when the host confirmed it, or
// "unsent" when the outbox kept it to send later. A message in the outbox
// shows as `#messages li[data-from="outbox"]` whose `data-id` is its
// mutation id; once sent it shows as a host row with that id.
//
// What the conflict cases read: after a setting, `data-state` is "saved",
// "unsent" or "conflict". The conflict view, `#conflict`, holds the host's
// value in `data-host` and the reader's in `data-mine`, and offers
// `button[data-choose="mine"]` and `button[data-choose="discard"]`; choosing
// ends in "saved" once the host holds the result.
//
// What the account cases (tests/browser/local.mjs) read: `#signout` signs
// out. With unsent writes the page sets "sign-out-offer" and shows
// `#unsent-offer` with `button[data-offer="send"]` and
// `button[data-offer="save"]`; it ends in "signed-out".
//
// What the photo case reads: a file picked in `#photo` goes with the
// message as its `photo`. The outbox holds the file, sends it to the fake
// host's `/api/upload` before the row, and the row's `photo` field holds
// the host's reference.
import { openSite, el } from "./shared/sitesync.js";

const $ = (id) => document.getElementById(id);
const status = (s) => {
  $("status").textContent = s;
  document.body.dataset.state = s;
};

// The signed-in account, kept per tab. The fake host takes the writer from
// the x-fake-author header, as a real host takes it from its own sign-in;
// every account here is made up.
// After a sign-out the tab is signed in as nobody until the reader signs in
// again, so a reload opens no account's store.
const DEFAULT_ACCOUNT = "reader-fake-1";
function account() {
  if (sessionStorage.getItem("smoke-signed-out")) return "";
  return sessionStorage.getItem("smoke-account") || DEFAULT_ACCOUNT;
}

// What the browser cases read back to check the page. `cursor(c)` is the
// cursor the local store holds for collection c, or "".
const smoke = (window.smoke = {
  reads: [],
  writes: [],
  reread: [],
  cursor: async (c) => (local ? (await local.cursor(c)) || "" : ""),
});

/** Ask the fake host for one page of a collection's changes after a cursor. */
async function readChanges({ collection, after, limit }) {
  const q = new URLSearchParams({ collection, limit: String(limit) });
  if (after) q.set("after", after);
  const r = await fetch(`/api/changes?${q}`, { headers: { "x-fake-author": account() } });
  const b = await r.json();
  // The cursor names another store; the local store reads again from the start.
  if (r.status === 409 && b.stale_cursor) return { stale: true };
  if (!b.ok) throw new Error(`changes ${collection}: ${r.status}`);
  return { rows: b.rows, cursor: b.cursor, more: b.more };
}

/** Read a collection's changes after the stored cursor into the local store. */
async function catchUp(collection) {
  if (!local) return; // signed out meanwhile
  const r = await local.catchUp(collection, readChanges);
  if (r.closed) return;
  if (r.reread !== null) smoke.reread.push({ collection, cursor: r.reread });
  smoke.reads.push({ collection, from: r.from || "", ids: r.ids, cursor: r.cursor });
}

/** Deliver one write from the outbox; throws when the answer never came. */
async function sendWrite(body) {
  const r = await fetch("/api/write", {
    method: "POST",
    headers: { "content-type": "application/json", "x-fake-author": account() },
    body: JSON.stringify(body),
  });
  const answer = await r.json();
  smoke.writes.push({ body, status: r.status, answer });
  if (r.status >= 500) throw new Error(`write ${body.collection}: ${r.status}`);
  return answer;
}

/**
 * The fake host's upload handle, of the shape `site.use("upload")` gives a
 * page on a host with an upload feature: `upload(file)` resolves to
 * `{ id }`, the host's reference for the file. The outbox passes the
 * file's SHA-256, which the fake host files it under. It throws when the
 * host did not take the file, so the outbox tries again.
 */
const fakeHostUpload = {
  async upload(file, { sha256 } = {}) {
    const r = await fetch(`/api/upload?${new URLSearchParams({ sha256 })}`, {
      method: "POST",
      headers: { "content-type": file.type || "application/octet-stream", "x-fake-author": account() },
      body: file,
    });
    const b = await r.json().catch(() => null);
    if (!r.ok || !b || !b.ok) throw new Error(`upload: ${r.status}`);
    return { id: b.ref, size: b.size, type: file.type || "" };
  },
};

let site;
let local; // the signed-in account's local store and outbox
let unsent = []; // the outbox's messages, as last read
let settingsOut = []; // the outbox's settings, refused ones included, as last read
let fromHost = { messages: [], settings: [] }; // the host rows the local store holds, as last read

const hostRows = (c) => [...fromHost[c]].sort((a, b) => a.seq - b.seq);
const settingsId = (channel) => `settings-${channel.replace(/[^A-Za-z0-9_-]/g, "-")}`;

function render() {
  $("who").textContent = account();
  $("channels").replaceChildren(
    ...site.rows("channels").map((c) => el("li", { "data-id": c.id }, `${c.name}: ${c.topic || ""}`)),
  );
  const all = [
    ...site.rows("messages").map((m) => ({ id: m.id, channel: m.channel, text: m.text, from: "git" })),
    ...hostRows("messages").map((m) => ({ id: m.id, channel: m.fields.channel, text: m.fields.text, from: "host" })),
  ];
  const held = new Set(all.map((m) => m.id));
  for (const w of unsent) {
    if (!held.has(w.id)) all.push({ id: w.id, channel: w.fields.channel, text: w.fields.text, from: "outbox" });
  }
  $("messages").replaceChildren(
    ...all.map((m) => el("li", { "data-id": m.id, "data-from": m.from }, `${m.channel} ${m.text}`)),
  );
  // The chosen channel's setting: the reader's unsent change, or the host's row.
  const id = settingsId($("channel").value);
  const mine = settingsOut.filter((w) => w.id === id && !w.refused).at(-1);
  const theirs = fromHost.settings.find((r) => r.id === id);
  $("notify").value = mine ? mine.fields.notify : theirs ? theirs.fields.notify : "all";
  renderConflict();
}

/** Show the first refused setting beside the host's row, with a choice. */
function renderConflict() {
  const box = $("conflict");
  const c = settingsOut.find((w) => w.refused);
  if (!c) {
    box.replaceChildren();
    for (const k of ["host", "mine", "mutation"]) delete box.dataset[k];
    return;
  }
  const host = c.refused.row ? c.refused.row.fields.notify : "";
  box.dataset.host = host;
  box.dataset.mine = c.fields.notify;
  box.dataset.mutation = c.mutation;
  box.replaceChildren(
    `${c.fields.channel}: you chose ${c.fields.notify}, but it was changed to ${host || "nothing"} elsewhere. `,
    el("button", { type: "button", "data-choose": "mine" }, `Keep ${c.fields.notify}`),
    " ",
    el("button", { type: "button", "data-choose": "discard" }, `Use ${host || "the other"}`),
  );
}

/** Read the outbox and the host rows again from the local store, and show them. */
async function show() {
  if (!local || local.closed) {
    unsent = [];
    settingsOut = [];
    fromHost = { messages: [], settings: [] };
    render();
    return;
  }
  const out = await local.list();
  unsent = out.filter((w) => w.collection === "messages");
  settingsOut = out.filter((w) => w.collection === "settings");
  fromHost = { messages: await local.rows("messages"), settings: await local.rows("settings") };
  render();
}

/** Open the signed-in account's outbox, and show what other tabs add or send. */
async function openOutbox() {
  if (local) local.close();
  local = await site.openLocal({ account: account(), send: sendWrite, upload: fakeHostUpload });
  // A confirmed write's host row is already in the local store.
  local.subscribe((ev) => {
    if (ev.type !== "signed-out") return show();
    // Another tab signed this account out; its store is already closed here.
    if (ev.from === "other") signedOut();
  });
}

/** Show the tab signed in as nobody. */
function signedOut() {
  local = null;
  sessionStorage.removeItem("smoke-account");
  sessionStorage.setItem("smoke-signed-out", "1");
  $("unsent-offer").hidden = true;
  $("unsent-offer").replaceChildren();
  show();
  status("signed-out");
}

/** Sign out; with unsent writes, offer to send them or save them to a file. */
async function signOut(unsentChoice) {
  if (!local) return status("signed-out");
  status("signing-out");
  const r = await local.signOut({ unsent: unsentChoice });
  if (r.signedOut) return signedOut();
  const box = $("unsent-offer");
  const n = r.unsent.length;
  box.replaceChildren(
    unsentChoice === "send" ? `${n} unsent writes could not be sent. ` : `You have ${n} unsent writes. `,
    el("button", { type: "button", "data-offer": "send" }, "Send them, then sign out"),
    " ",
    el("button", { type: "button", "data-offer": "save" }, "Save them to a file, then sign out"),
  );
  box.hidden = false;
  status("sign-out-offer");
}

/** Catch up, unless the network is off; then show what the local store holds. */
async function refreshIfOnline() {
  try {
    await refresh();
  } catch (err) {
    // Offline: show what this account read last time.
    if (navigator.onLine || !(err instanceof TypeError)) throw err;
  }
  await show();
}

async function refresh() {
  await catchUp("messages");
  await catchUp("settings");
  await show();
}

/**
 * Send the outbox and say what became of the settings with these mutation
 * ids: "conflict" when the host refused one, "unsent" when one still waits,
 * and "saved" when the host holds them all.
 */
async function settle(mutations) {
  const store = local;
  await store.flush();
  if (store.closed) return "signed-out";
  const left = (await store.list()).filter((w) => mutations.includes(w.mutation));
  if (left.length === 0 || left.some((w) => w.refused)) await refresh();
  else await show();
  if (left.some((w) => w.refused)) return "conflict";
  return left.length ? "unsent" : "saved";
}

async function main() {
  site = await openSite("./");
  // Keep this build so the page opens offline; the cases read the result.
  smoke.shell = site.openShell();
  smoke.shell.then((r) => (smoke.shellResult = { ok: r.ok, reason: r.reason || "" }));
  $("channel").replaceChildren(...site.rows("channels").map((c) => el("option", { value: c.id }, c.name)));
  if (account()) {
    await openOutbox();
    await refreshIfOnline();
  } else await show();

  $("signin").addEventListener("submit", async (e) => {
    e.preventDefault();
    sessionStorage.removeItem("smoke-signed-out");
    sessionStorage.setItem("smoke-account", $("account").value);
    await openOutbox();
    await refreshIfOnline();
    status("signed-in");
  });

  $("signout").addEventListener("click", () => signOut());
  $("unsent-offer").addEventListener("click", (e) => {
    const b = e.target.closest("button[data-offer]");
    if (b) signOut(b.dataset.offer);
  });

  $("post").addEventListener("submit", async (e) => {
    e.preventDefault();
    if (!local) return status("signed-out");
    status("sending");
    const photo = $("photo").files[0];
    const entry = await local.add({
      collection: "messages",
      kind: "append",
      at: new Date().toISOString(),
      fields: { channel: $("channel").value, text: $("text").value },
      files: photo ? { photo } : undefined,
    });
    $("text").value = "";
    $("photo").value = "";
    await show();
    if (navigator.onLine) await local.flush();
    const waiting = (await local.list()).some((w) => w.mutation === entry.mutation);
    if (!waiting) await refresh();
    await show();
    status(waiting ? "unsent" : "sent");
  });

  $("notify").addEventListener("change", async () => {
    if (!local) return status("signed-out");
    const channel = $("channel").value;
    const seen = fromHost.settings.find((r) => r.id === settingsId(channel));
    const entry = await local.add({
      collection: "settings",
      kind: "state",
      id: settingsId(channel),
      base: seen ? seen.version : null,
      at: new Date().toISOString(),
      fields: { channel, notify: $("notify").value },
    });
    await show();
    if (!navigator.onLine) {
      status("unsent");
      return;
    }
    status("saving");
    status(await settle([entry.mutation]));
  });

  $("conflict").addEventListener("click", async (e) => {
    const b = e.target.closest("button[data-choose]");
    const mutation = $("conflict").dataset.mutation;
    if (!b || !mutation || !local) return;
    status("saving");
    const again = await local.resolve(mutation, b.dataset.choose);
    if (!again) {
      // Discarded, or another tab settled it first.
      await show();
      status("saved");
      return;
    }
    await show();
    status(navigator.onLine ? await settle([again.mutation]) : "unsent");
  });

  window.addEventListener("offline", () => status("offline"));
  window.addEventListener("online", async () => {
    if (!local) return;
    // A sign-out may end while this runs; then the tab stays signed out.
    const store = local;
    const still = () => local === store;
    status("reconnecting");
    const waiting = settingsOut.filter((w) => !w.refused).map((w) => w.mutation);
    if (waiting.length) {
      const s = await settle(waiting);
      if (still()) status(s);
      return;
    }
    await local.flush();
    if (!still()) return;
    await refresh();
    if (still()) status("caught-up");
  });

  $("channel").addEventListener("change", render);
  status("ready");
}

main().catch((err) => {
  status("failed");
  throw err;
});
