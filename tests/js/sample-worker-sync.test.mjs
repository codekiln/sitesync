// The sample ChatGPT Site Worker route for offline sync,
// tests/browser/sample-worker/sync.mjs, run against the D1 stand-in on
// Node's own SQLite, and its local runner, serve.mjs. Each test name says
// what a request tries and what must happen. The browser cases that run the
// route are in tests/browser/contract.mjs. Every account is made up.

import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { makeSyncRoute, MAX_BODY_BYTES, MAX_TEXT } from "../browser/sample-worker/sync.mjs";
import { FakeD1 } from "../browser/sample-worker/d1.mjs";

const ORIGIN = "https://sample-fake.example";
const COLLECTIONS = { messages: "append", settings: "state" };

function setup() {
  let t = 0;
  const route = makeSyncRoute({ collections: COLLECTIONS }, { now: () => `2026-01-01T00:00:${String(t++).padStart(2, "0")}Z` });
  const db = new FakeD1();
  return { route, db, env: { DB: db } };
}

function write(body, { reader = "reader-fake-1", headers = {}, raw } = {}) {
  const h = { "content-type": "application/json", origin: ORIGIN, ...headers };
  if (reader) h["oai-authenticated-user-id"] = reader;
  return new Request(`${ORIGIN}/api/write`, { method: "POST", headers: h, body: raw ?? JSON.stringify(body) });
}

const read = (query) => new Request(`${ORIGIN}/api/changes?${new URLSearchParams(query)}`);

async function call(s, req) {
  const r = await s.route(req, s.env);
  return { status: r.status, body: await r.json() };
}

const message = (mutation, text = "A made-up message.") => ({ collection: "messages", kind: "append", mutation, fields: { text } });
const setting = (id, mutation, base, notify) => ({ collection: "settings", kind: "state", mutation, id, base, fields: { notify } });

test("a write takes its writer from the host's header and answers the row", async () => {
  const s = setup();
  const r = await call(s, write(message("mut-fake-1"), { headers: { "oai-authenticated-user-full-name": "Sam%20Fake" } }));
  assert.equal(r.status, 200);
  assert.equal(r.body.applied, true);
  assert.deepEqual(r.body.row.author, { id: "reader-fake-1", name: "Sam Fake" });
  assert.equal(r.body.row.id, "mut-fake-1");
  assert.equal(r.body.row.version, 1);
  assert.equal(r.body.row.seq, 1);
});

test("a write without the host's sign-in header is refused with 401", async () => {
  const s = setup();
  const r = await call(s, write(message("mut-fake-1"), { reader: null }));
  assert.equal(r.status, 401);
});

test("a writer named in the body is refused, so a reader cannot write as another", async () => {
  const s = setup();
  for (const key of ["author", "member_id"]) {
    const r = await call(s, write({ ...message(`mut-fake-${key}`), [key]: "reader-fake-2" }));
    assert.equal(r.status, 400, key);
    assert.match(r.body.error, /unknown key/);
  }
  const held = await call(s, read({ collection: "messages" }));
  assert.equal(held.body.rows.length, 0);
});

test("a write from another origin is refused with 403", async () => {
  const s = setup();
  const r = await call(s, write(message("mut-fake-1"), { headers: { origin: "https://elsewhere-fake.example" } }));
  assert.equal(r.status, 403);
});

test("a write sent as a form, which skips the browser's preflight, is refused with 403", async () => {
  const s = setup();
  const r = await call(s, write(message("mut-fake-1"), { headers: { "content-type": "text/plain" } }));
  assert.equal(r.status, 403);
});

test("a body larger than the limit is refused with 413", async () => {
  const s = setup();
  const r = await call(s, write(null, { raw: "x".repeat(MAX_BODY_BYTES + 1) }));
  assert.equal(r.status, 413);
});

test("a field longer than the limit is refused", async () => {
  const s = setup();
  const r = await call(s, write(message("mut-fake-1", "x".repeat(MAX_TEXT + 1))));
  assert.equal(r.status, 400);
});

test("a field holding an object is refused", async () => {
  const s = setup();
  const r = await call(s, write({ ...message("mut-fake-1"), fields: { text: { nested: true } } }));
  assert.equal(r.status, 400);
});

test("an append write whose id is not its mutation id is refused", async () => {
  const s = setup();
  const r = await call(s, write({ ...message("mut-fake-1"), id: "row-fake-other" }));
  assert.equal(r.status, 400);
});

test("an append write aimed at a state collection, to skip its version check, is refused", async () => {
  const s = setup();
  const r = await call(s, write({ collection: "settings", kind: "append", mutation: "mut-fake-1", fields: { notify: "all" } }));
  assert.equal(r.status, 400);
});

test("a write to a collection the site does not list is refused", async () => {
  const s = setup();
  const r = await call(s, write({ ...message("mut-fake-1"), collection: "secrets" }));
  assert.equal(r.status, 400);
});

test("a repeated mutation id answers success with the first row and stores no second row", async () => {
  const s = setup();
  const first = await call(s, write(message("mut-fake-1")));
  const again = await call(s, write(message("mut-fake-1", "A changed made-up message.")));
  assert.equal(again.status, 200);
  assert.equal(again.body.applied, false);
  assert.deepEqual(again.body.row, first.body.row);
  const held = await call(s, read({ collection: "messages" }));
  assert.equal(held.body.rows.length, 1);
  assert.deepEqual(held.body.rows[0], first.body.row);
});

test("a repeated state mutation answers the row its first delivery left, after the row changed", async () => {
  const s = setup();
  const first = await call(s, write(setting("settings-git-lobby", "mut-fake-1", null, "all")));
  await call(s, write(setting("settings-git-lobby", "mut-fake-2", 1, "none")));
  const again = await call(s, write(setting("settings-git-lobby", "mut-fake-1", null, "all")));
  assert.equal(again.status, 200);
  assert.equal(again.body.applied, false);
  assert.deepEqual(again.body.row, first.body.row);
});

test("an append row delivered again to a store that forgot its mutation ids is not stored twice", async () => {
  const s = setup();
  await call(s, write(message("mut-fake-1")));
  s.db.rows("DELETE FROM sitesync_mutations");
  const again = await call(s, write(message("mut-fake-1")));
  assert.equal(again.status, 200);
  assert.equal(again.body.applied, false);
  assert.equal((await call(s, read({ collection: "messages" }))).body.rows.length, 1);
});

test("a state write against a version the row no longer has is refused with the current row", async () => {
  const s = setup();
  await call(s, write(setting("settings-git-lobby", "mut-fake-1", null, "mentions")));
  const phone = await call(s, write(setting("settings-git-lobby", "mut-fake-2", 1, "all")));
  const laptop = await call(s, write(setting("settings-git-lobby", "mut-fake-3", 1, "none")));
  assert.equal(laptop.status, 409);
  assert.equal(laptop.body.conflict, true);
  assert.deepEqual(laptop.body.row, phone.body.row);
  const again = await call(s, write(setting("settings-git-lobby", "mut-fake-4", 2, "none")));
  assert.equal(again.status, 200);
  assert.equal(again.body.row.version, 3);
});

test("a new state row whose id is taken is refused with the current row", async () => {
  const s = setup();
  const first = await call(s, write(setting("settings-git-lobby", "mut-fake-1", null, "all")));
  const other = await call(s, write(setting("settings-git-lobby", "mut-fake-2", null, "none"), { reader: "reader-fake-2" }));
  assert.equal(other.status, 409);
  assert.deepEqual(other.body.row, first.body.row);
});

test("_schema goes to the schema column and stays out of the row's fields", async () => {
  const s = setup();
  const r = await call(s, write({ ...message("mut-fake-1"), fields: { text: "A made-up message.", _schema: 2 } }));
  assert.deepEqual(r.body.row.fields, { text: "A made-up message." });
  assert.equal(s.db.rows("SELECT schema FROM rows")[0].schema, 2);
});

test("reads after a cursor return the rows changed after it, in sequence order, a page at a time", async () => {
  const s = setup();
  for (let i = 1; i <= 5; i++) await call(s, write(message(`mut-fake-${i}`)));
  const first = await call(s, read({ collection: "messages", limit: "2" }));
  assert.deepEqual(first.body.rows.map((r) => r.id), ["mut-fake-1", "mut-fake-2"]);
  assert.equal(first.body.more, true);
  const next = await call(s, read({ collection: "messages", limit: "10", after: first.body.cursor }));
  assert.deepEqual(next.body.rows.map((r) => r.id), ["mut-fake-3", "mut-fake-4", "mut-fake-5"]);
  assert.equal(next.body.more, false);
  const none = await call(s, read({ collection: "messages", after: next.body.cursor }));
  assert.deepEqual(none.body.rows, []);
  assert.equal(none.body.cursor, next.body.cursor);
});

test("a changed state row moves after the cursor", async () => {
  const s = setup();
  await call(s, write(setting("settings-git-lobby", "mut-fake-1", null, "all")));
  const c = (await call(s, read({ collection: "settings" }))).body.cursor;
  await call(s, write(setting("settings-git-lobby", "mut-fake-2", 1, "none")));
  const r = await call(s, read({ collection: "settings", after: c }));
  assert.deepEqual(r.body.rows.map((x) => x.fields.notify), ["none"]);
});

test("a cursor from another store is refused with stale_cursor", async () => {
  const s = setup();
  await call(s, write(message("mut-fake-1")));
  const r = await call(s, read({ collection: "messages", after: "fake-store-other:1" }));
  assert.equal(r.status, 409);
  assert.equal(r.body.stale_cursor, true);
});

test("a cursor past the store's end is refused with stale_cursor", async () => {
  const s = setup();
  const c = (await call(s, read({ collection: "messages" }))).body.cursor;
  const store = c.slice(0, c.lastIndexOf(":"));
  const r = await call(s, read({ collection: "messages", after: `${store}:99` }));
  assert.equal(r.status, 409);
});

test("a malformed cursor or limit is refused with 400", async () => {
  const s = setup();
  for (const q of [{ after: "no-colon" }, { after: "store:-1" }, { after: ":1" }, { limit: "0" }, { limit: "1001" }, { limit: "1e3" }]) {
    const r = await call(s, read({ collection: "messages", ...q }));
    assert.equal(r.status, 400, JSON.stringify(q));
  }
});

test("a route with no D1 binding answers 503", async () => {
  const route = makeSyncRoute({ collections: COLLECTIONS });
  const r = await route(write(message("mut-fake-1")), {});
  assert.equal(r.status, 503);
});

/** Start serve.mjs and read its address. */
async function serve() {
  const child = spawn(process.execPath, [fileURLToPath(new URL("../browser/sample-worker/serve.mjs", import.meta.url))], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const port = await new Promise((ok, no) => {
    createInterface({ input: child.stdout }).on("line", (l) => {
      const m = /"http:\/\/127\.0\.0\.1:(\d+)"/.exec(l);
      if (m) ok(m[1]);
    });
    child.on("exit", (c) => no(new Error(`serve.mjs exited with ${c}`)));
  });
  return { child, base: `http://127.0.0.1:${port}` };
}

test("the runner drops a host sign-in header the browser sent, so a page cannot name its own writer", async () => {
  const { child, base } = await serve();
  try {
    const r = await fetch(`${base}/api/write`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: base, "oai-authenticated-user-id": "reader-fake-2" },
      body: JSON.stringify(message("mut-fake-1")),
    });
    assert.equal(r.status, 401);
    const ok = await fetch(`${base}/api/write`, {
      method: "POST",
      headers: { "content-type": "application/json", origin: base, "x-fake-author": "reader-fake-1", "oai-authenticated-user-id": "reader-fake-2" },
      body: JSON.stringify(message("mut-fake-2")),
    });
    assert.equal((await ok.json()).row.author.id, "reader-fake-1");
  } finally {
    child.kill();
  }
});

test("the runner refuses a break that names no rule", async () => {
  const { child, base } = await serve();
  try {
    const r = await fetch(`${base}/api/control`, { method: "POST", body: JSON.stringify({ break: "skip_auth" }) });
    assert.equal(r.status, 400);
    for (const rule of ["apply_twice", "read_from_start", "accept_any_store", "ignore_base", "none"]) {
      const b = await fetch(`${base}/api/control`, { method: "POST", body: JSON.stringify({ break: rule }) });
      assert.equal(b.status, 200, rule);
    }
  } finally {
    child.kill();
  }
});
