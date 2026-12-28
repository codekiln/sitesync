// The synthetic page the browser smoke test opens on sitesync-fake-sync-host.
//
// It reads git's rows with the browser module's openSite, then writes and
// reads rows on the fake host with plain fetch calls. It has no service
// worker, outbox or local store: those belong to the browser module itself
// (openspec/changes/add-offline-sync-contract, tasks group 4), not to a
// test page.
import { openSite, el } from "./shared/sitesync.js";

// A made-up reader. The fake host takes the writer from this header, as a
// real host takes it from its own sign-in.
const AUTHOR = { "x-fake-author": "reader-fake-1", "x-fake-author-name": "Sample Reader" };

const $ = (id) => document.getElementById(id);
const status = (s) => {
  $("status").textContent = s;
  document.body.dataset.state = s;
};

/** Every row of a collection the host holds, read after the cursor page by page. */
async function changes(collection) {
  const rows = [];
  let after = "";
  for (;;) {
    const q = new URLSearchParams({ collection, limit: "100" });
    if (after) q.set("after", after);
    const r = await fetch(`/api/changes?${q}`);
    if (!r.ok) throw new Error(`changes ${collection}: ${r.status}`);
    const b = await r.json();
    rows.push(...b.rows);
    if (!b.more) return rows;
    after = b.cursor;
  }
}

async function write(body) {
  const r = await fetch("/api/write", {
    method: "POST",
    headers: { "content-type": "application/json", ...AUTHOR },
    body: JSON.stringify({ at: new Date().toISOString(), ...body }),
  });
  const b = await r.json();
  if (!b.ok) throw new Error(`write ${body.collection}: ${r.status}`);
  return b.row;
}

let site;
let settings = new Map(); // channel -> the host's row, so a write names the version it saw

function render(hostMessages) {
  $("channels").replaceChildren(
    ...site.rows("channels").map((c) => el("li", { "data-id": c.id }, `${c.name}: ${c.topic || ""}`)),
  );
  const all = [
    ...site.rows("messages").map((m) => ({ id: m.id, channel: m.channel, text: m.text, from: "git" })),
    ...hostMessages.map((m) => ({ id: m.id, channel: m.fields.channel, text: m.fields.text, from: "host" })),
  ];
  $("messages").replaceChildren(
    ...all.map((m) => el("li", { "data-id": m.id, "data-from": m.from }, `${m.channel} ${m.text}`)),
  );
  const s = settings.get($("channel").value);
  $("notify").value = s ? s.fields.notify : "all";
}

async function refresh() {
  const [msgs, sets] = await Promise.all([changes("messages"), changes("settings")]);
  settings = new Map(sets.map((r) => [r.fields.channel, r]));
  render(msgs);
}

async function main() {
  site = await openSite("./");
  $("channel").replaceChildren(...site.rows("channels").map((c) => el("option", { value: c.id }, c.name)));
  await refresh();

  $("post").addEventListener("submit", async (e) => {
    e.preventDefault();
    status("sending");
    try {
      await write({
        collection: "messages",
        kind: "append",
        mutation: crypto.randomUUID(),
        fields: { channel: $("channel").value, text: $("text").value },
      });
      $("text").value = "";
      await refresh();
      status("sent");
    } catch (err) {
      status("failed");
      throw err;
    }
  });

  $("notify").addEventListener("change", async () => {
    const channel = $("channel").value;
    const seen = settings.get(channel);
    status("saving");
    try {
      await write({
        collection: "settings",
        kind: "state",
        mutation: crypto.randomUUID(),
        id: `settings-${channel.replace(/[^A-Za-z0-9_-]/g, "-")}`,
        base: seen ? seen.version : null,
        fields: { channel, notify: $("notify").value },
      });
      await refresh();
      status("saved");
    } catch (err) {
      status("failed");
      throw err;
    }
  });

  $("channel").addEventListener("change", refresh);
  status("ready");
}

main().catch((err) => {
  status("failed");
  throw err;
});
