// The synthetic page the browser cases open on sitesync-fake-sync-host.
//
// It reads git's rows with the browser module's openSite, then writes and
// reads rows on the fake host with plain fetch calls. It keeps only what the
// host-contract cases need: the signed-in account, per tab; each account's
// last cursor and the host rows read so far, in localStorage, so a reopened
// tab presents its old cursor; and one unsent setting, in memory, sent when
// the network returns. It has no service worker, outbox or local database:
// those belong to the browser module itself
// (openspec/changes/add-offline-sync-contract, tasks group 4), not to a
// test page.
//
// What the outbox cases (tests/browser/outbox.mjs) read from the page: after
// a write, `data-state` on the body is "sent" when the host confirmed it,
// "unsent" when the page kept it to send later, or "not-sent" when the send
// failed and nothing kept it, which is all a page can do without an outbox.
// A message the page keeps unsent shows as `#messages li[data-from="outbox"]`
// whose `data-id` is its mutation id; once sent it shows as a host row with
// that id. Task 4.2 makes the page keep writes in the browser module's
// outbox.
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

// What the browser cases read back to check the page.
const smoke = (window.smoke = { reads: [], writes: [], reread: [] });

/** The account's saved cursors and host rows, by collection. */
function load() {
  try {
    const v = JSON.parse(localStorage.getItem(`smoke:${account()}`) || "null");
    if (v && v.cursors && v.rows) return v;
  } catch {
    // a damaged entry: start again
  }
  return { cursors: {}, rows: {} };
}
let saved = load();
const save = () => localStorage.setItem(`smoke:${account()}`, JSON.stringify(saved));

/** Read a collection's changes after the saved cursor, page by page. */
async function catchUp(collection) {
  const from = saved.cursors[collection] || "";
  let after = from;
  const got = [];
  for (;;) {
    const q = new URLSearchParams({ collection, limit: "100" });
    if (after) q.set("after", after);
    const r = await fetch(`/api/changes?${q}`);
    const b = await r.json();
    if (r.status === 409 && b.stale_cursor) {
      // The cursor names another store: read the collection from the start.
      smoke.reread.push({ collection, cursor: after, store: b.store });
      saved.rows[collection] = {};
      delete saved.cursors[collection];
      return catchUp(collection);
    }
    if (!b.ok) throw new Error(`changes ${collection}: ${r.status}`);
    got.push(...b.rows);
    after = b.cursor;
    if (!b.more) break;
  }
  const held = (saved.rows[collection] ||= {});
  for (const row of got) held[row.id] = row;
  saved.cursors[collection] = after;
  save();
  smoke.reads.push({ collection, from, ids: got.map((r) => r.id), cursor: after });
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
let pending = null; // one setting written while offline, sent when the network returns

const hostRows = (c) => Object.values(saved.rows[c] || {}).sort((a, b) => a.seq - b.seq);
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
  $("messages").replaceChildren(
    ...all.map((m) => el("li", { "data-id": m.id, "data-from": m.from }, `${m.channel} ${m.text}`)),
  );
  if (!pending) {
    const s = (saved.rows.settings || {})[settingsId($("channel").value)];
    $("notify").value = s ? s.fields.notify : "all";
  }
}

async function refresh() {
  await catchUp("messages");
  await catchUp("settings");
  render();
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
  try {
    await refresh();
  } catch (err) {
    // Opened offline: show what this account read last time.
    if (navigator.onLine || !(err instanceof TypeError)) throw err;
    render();
  }

  $("signin").addEventListener("submit", async (e) => {
    e.preventDefault();
    sessionStorage.setItem("smoke-account", $("account").value);
    saved = load();
    await refresh();
    status("signed-in");
  });

  $("post").addEventListener("submit", async (e) => {
    e.preventDefault();
    status("sending");
    let answer;
    try {
      ({ answer } = await write({
        collection: "messages",
        kind: "append",
        mutation: crypto.randomUUID(),
        fields: { channel: $("channel").value, text: $("text").value },
      }));
    } catch (err) {
      if (!(err instanceof TypeError)) throw err;
      // The network failed and there is no outbox to keep the message.
      status("not-sent");
      return;
    }
    if (!answer.ok) throw new Error("write messages failed");
    $("text").value = "";
    await refresh();
    status("sent");
  });

  $("notify").addEventListener("change", async () => {
    const channel = $("channel").value;
    const seen = (saved.rows.settings || {})[settingsId(channel)];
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
    await refresh();
    status("caught-up");
  });

  $("channel").addEventListener("change", render);
  status("ready");
}

main().catch((err) => {
  status("failed");
  throw err;
});
