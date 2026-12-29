// The synthetic page the browser cases open on sitesync-fake-sync-host.
//
// It reads git's rows with the browser module's openSite, and opens the
// signed-in account's local store with site.openLocal. Each message the
// reader writes goes into that store's outbox, which sends it to the fake
// host. The page reads the host's rows after the stored cursor with the
// store's catchUp, so a reopened tab presents its old cursor and an offline
// tab shows what it read last. It keeps the signed-in account per tab, and
// one unsent setting in memory, sent when the network returns. The conflict
// view, sign-out and the app shell come with tasks 4.1, 4.3 and 4.4 of
// openspec/changes/add-offline-sync-contract.
//
// What the outbox cases (tests/browser/outbox.mjs) read from the page: after
// a write, `data-state` on the body is "sent" when the host confirmed it, or
// "unsent" when the outbox kept it to send later. A message in the outbox
// shows as `#messages li[data-from="outbox"]` whose `data-id` is its
// mutation id; once sent it shows as a host row with that id.
import { openSite, el } from "./shared/sitesync.js";

const $ = (id) => document.getElementById(id);
const status = (s) => {
  $("status").textContent = s;
  document.body.dataset.state = s;
};

// The signed-in account, kept per tab. The fake host takes the writer from
// the x-fake-author header, as a real host takes it from its own sign-in;
// every account here is made up.
const DEFAULT_ACCOUNT = "reader-fake-1";
function account() {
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
  const r = await fetch(`/api/changes?${q}`);
  const b = await r.json();
  // The cursor names another store; the local store reads again from the start.
  if (r.status === 409 && b.stale_cursor) return { stale: true };
  if (!b.ok) throw new Error(`changes ${collection}: ${r.status}`);
  return { rows: b.rows, cursor: b.cursor, more: b.more };
}

/** Read a collection's changes after the stored cursor into the local store. */
async function catchUp(collection) {
  const r = await local.catchUp(collection, readChanges);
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

async function write(body) {
  const sent = { at: new Date().toISOString(), ...body };
  const r = await fetch("/api/write", {
    method: "POST",
    headers: { "content-type": "application/json", "x-fake-author": account() },
    body: JSON.stringify(sent),
  });
  const answer = await r.json();
  smoke.writes.push({ body: sent, status: r.status, answer });
  return { status: r.status, answer };
}

let site;
let local; // the signed-in account's local store and outbox
let unsent = []; // the outbox's messages, as last read
let fromHost = { messages: [], settings: [] }; // the host rows the local store holds, as last read
let pending = null; // one setting written while offline, sent when the network returns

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
  if (!pending) {
    const s = fromHost.settings.find((r) => r.id === settingsId($("channel").value));
    $("notify").value = s ? s.fields.notify : "all";
  }
}

/** Read the outbox and the host rows again from the local store, and show them. */
async function show() {
  unsent = (await local.list()).filter((w) => w.collection === "messages");
  fromHost = { messages: await local.rows("messages"), settings: await local.rows("settings") };
  render();
}

/** Open the signed-in account's outbox, and show what other tabs add or send. */
async function openOutbox() {
  if (local) local.close();
  local = await site.openLocal({ account: account(), send: sendWrite });
  // A confirmed write's host row is already in the local store.
  local.subscribe(() => show());
}

async function refresh() {
  await catchUp("messages");
  await catchUp("settings");
  await show();
}

/** Send the setting; a refusal shows the host's row beside the reader's. */
async function sendSetting(setting) {
  const { status: code, answer } = await write(setting);
  if (code === 409 && answer.conflict) {
    $("conflict").textContent = `yours: ${setting.fields.notify}; the host's: ${answer.row ? answer.row.fields.notify : "none"}`;
    $("conflict").dataset.host = answer.row ? answer.row.fields.notify : "";
    $("conflict").dataset.mine = setting.fields.notify;
    pending = null;
    await refresh();
    status("conflict");
    return;
  }
  if (!answer.ok) throw new Error(`write settings: ${code}`);
  pending = null;
  await refresh();
  status("saved");
}

async function main() {
  site = await openSite("./");
  $("channel").replaceChildren(...site.rows("channels").map((c) => el("option", { value: c.id }, c.name)));
  await openOutbox();
  try {
    await refresh();
  } catch (err) {
    // Opened offline: show what this account read last time.
    if (navigator.onLine || !(err instanceof TypeError)) throw err;
  }
  await show();

  $("signin").addEventListener("submit", async (e) => {
    e.preventDefault();
    sessionStorage.setItem("smoke-account", $("account").value);
    await openOutbox();
    await refresh();
    await show();
    status("signed-in");
  });

  $("post").addEventListener("submit", async (e) => {
    e.preventDefault();
    status("sending");
    const entry = await local.add({
      collection: "messages",
      kind: "append",
      at: new Date().toISOString(),
      fields: { channel: $("channel").value, text: $("text").value },
    });
    $("text").value = "";
    await show();
    if (navigator.onLine) await local.flush();
    const waiting = (await local.list()).some((w) => w.mutation === entry.mutation);
    if (!waiting) await refresh();
    await show();
    status(waiting ? "unsent" : "sent");
  });

  $("notify").addEventListener("change", async () => {
    const channel = $("channel").value;
    const seen = fromHost.settings.find((r) => r.id === settingsId(channel));
    const setting = {
      collection: "settings",
      kind: "state",
      mutation: crypto.randomUUID(),
      id: settingsId(channel),
      base: seen ? seen.version : null,
      fields: { channel, notify: $("notify").value },
    };
    if (!navigator.onLine) {
      pending = setting;
      status("unsent");
      return;
    }
    status("saving");
    await sendSetting(setting);
  });

  window.addEventListener("offline", () => status("offline"));
  window.addEventListener("online", async () => {
    status("reconnecting");
    if (pending) return sendSetting(pending);
    await local.flush();
    await refresh();
    await show();
    status("caught-up");
  });

  $("channel").addEventListener("change", render);
  status("ready");
}

main().catch((err) => {
  status("failed");
  throw err;
});
