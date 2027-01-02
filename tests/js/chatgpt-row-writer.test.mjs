// The ChatGPT row writer in site/shared/sitesync.js, sending to the sample
// Worker route, tests/browser/sample-worker/sync.mjs, on the D1 stand-in.
// The page's fetch reaches the route in this process; the stand-in adds the
// host's sign-in header from a made-up account, as a Site would from its
// own sign-in. Every account, id and row is made up.
//
// Node has no IndexedDB, so the writer's outbox here is a small in-memory
// one with the same rule as openLocal's: a send that throws keeps the write
// and the next flush sends it again with the same mutation id. The real
// outbox's retries run in the browser cases (tests/browser/contract.mjs).

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { open } from "./stand-ins.mjs";
import { makeSyncRoute, routeCollections } from "../browser/sample-worker/sync.mjs";
import { FakeD1 } from "../browser/sample-worker/d1.mjs";

const ORIGIN = "https://site.example";

/** The reading-list manifest of crates/sitesync-chatgpt/tests/e2e.rs. */
const READING_LIST = {
  site: "reading-list",
  copies: ["chatgpt"],
  collections: {
    comments: {
      kind: "append",
      reach: "git",
      fields: {
        book: { type: "text", required: true, pattern: "[a-z0-9-]{1,40}" },
        text: { type: "text", required: true, max: 300 },
      },
      on: { chatgpt: "write" },
    },
    ratings: {
      kind: "state",
      reach: "git",
      target: "book",
      fields: {
        book: { type: "text", required: true, pattern: "[a-z0-9-]{1,40}" },
        stars: { type: "int", min: 1, max: 5 },
      },
      on: { chatgpt: "write" },
    },
  },
};

const FILES = { "data/comments.jsonl": "", "data/ratings.jsonl": "" };
const FIXTURE = new URL("../../crates/sitesync-chatgpt/tests/fixtures/page-writer-rows.json", import.meta.url);

/**
 * A Site on this machine: the sample route on a D1 stand-in, reached by the
 * page's fetch. `reader` is the made-up account the host signs in, or null
 * for a visitor who is not signed in; `db: false` leaves the binding out.
 * `lose` drops the next N answers after the route has run, as a network
 * would.
 */
function fakeSite({ reader = "u_fake_writer1", db = true } = {}) {
  let t = 0;
  const route = makeSyncRoute(
    { collections: routeCollections(READING_LIST, "chatgpt") },
    { now: () => `2026-12-31T10:00:${String(t++).padStart(2, "0")}Z` },
  );
  const host = { reader, db: db ? new FakeD1() : null, lose: 0, writes: 0 };
  const call = (path) => async (init = {}) => {
    const headers = { ...(init.headers || {}), origin: ORIGIN };
    // The host's header comes from its sign-in, never from the page.
    for (const k of Object.keys(headers)) if (k.toLowerCase().startsWith("oai-")) delete headers[k];
    if (host.reader) headers["oai-authenticated-user-id"] = host.reader;
    const res = await route(new Request(`${ORIGIN}${path}`, { ...init, headers }), host.db ? { DB: host.db } : {});
    if (path === "/api/write") host.writes++;
    if (path === "/api/write" && host.lose > 0) {
      host.lose--;
      throw new TypeError("fetch failed");
    }
    return res;
  };
  host.routes = { "/api/account": call("/api/account"), "/api/write": call("/api/write") };
  host.rows = () => {
    try {
      return host.db ? host.db.rows("SELECT * FROM rows ORDER BY seq") : [];
    } catch {
      return []; // the route never created its tables
    }
  };
  return host;
}

/** An outbox in memory, with openLocal's retry rule. Mutation ids come from `ids`. */
function memoryLocal(send, ids) {
  const outbox = [];
  return {
    opened: true,
    async add(w) {
      const mutation = ids.shift();
      const entry = { mutation, collection: w.collection, kind: w.kind, id: w.kind === "append" ? mutation : w.id, base: w.kind === "state" ? (w.base ?? null) : null, at: w.at ?? "2026-12-31T09:59:00Z", fields: w.fields };
      outbox.push(entry);
      return entry;
    },
    async flush() {
      for (const e of [...outbox]) {
        let answer;
        try {
          answer = await send({ collection: e.collection, kind: e.kind, mutation: e.mutation, id: e.id, base: e.base, at: e.at, fields: e.fields });
        } catch {
          return outbox.length;
        }
        if (answer.ok) outbox.splice(outbox.indexOf(e), 1);
        else e.refused = answer;
      }
      return outbox.filter((e) => !e.refused).length;
    },
    async list() {
      return [...outbox];
    },
  };
}

/** A reading-list page on a ChatGPT copy, writing to `host`. */
async function pageOn(host, opts = {}) {
  const { ids = [], copy = "chatgpt", hostTag = "chatgpt" } = opts;
  // `on` given as undefined stays undefined: the writer must then be off.
  const on = Object.hasOwn(opts, "on") ? opts.on : true;
  const opened = await open({ manifest: READING_LIST, copy, host: hostTag, files: FILES, routes: host.routes });
  const { site, fetch } = opened;
  if (on !== undefined) site.env.hostRowWrites = on;
  const accounts = [];
  site.openLocal = async ({ account, send }) => {
    accounts.push(account);
    return memoryLocal(send, ids);
  };
  return { site, fetch, accounts };
}

// The stand-in's open() builds the environment the Site reads; the writer
// reads hostRowWrites from that same object.
async function writerOn(host, opts = {}) {
  const p = await pageOn(host, opts);
  return { ...p, writer: await p.site.hostWriter(opts.collection || "comments") };
}

test("the module pages import never turns the ChatGPT writer on", () => {
  const src = readFileSync(new URL("../../site/shared/sitesync.js", import.meta.url), "utf8");
  const browserEnv = src.slice(src.indexOf("function inBrowser()"), src.indexOf("export function openSite"));
  assert.ok(browserEnv.includes("createSitesync({"), "the browser environment is where the test looks");
  assert.ok(!browserEnv.includes("hostRowWrites"));
});

test("the published chat build stays static: no Worker and no write route ships", () => {
  assert.throws(() => readFileSync(new URL("../../site/chat/worker/ai.js", import.meta.url)), /ENOENT/);
});

test("a ChatGPT copy gets no writer unless its environment turns it on, and asks the Site nothing", async () => {
  for (const on of [undefined, false, "true", 1]) {
    const host = fakeSite();
    const { writer, fetch } = await writerOn(host, { on });
    assert.equal(writer, null, `hostRowWrites ${JSON.stringify(on)}`);
    assert.ok(!fetch.calls.some((c) => c.url.includes("/api/")), "no request to the Site");
  }
});

test("another host or a collection the copy cannot write gets no writer", async () => {
  const host = fakeSite();
  assert.equal((await writerOn(host, { copy: "chatgpt", hostTag: "claude" })).writer, null);
  assert.equal((await writerOn(host, { collection: "nothing" })).writer, null);
  const formOnly = structuredClone(READING_LIST);
  formOnly.copies.push("pages");
  const p = await open({ manifest: { ...formOnly, collections: { ...formOnly.collections, comments: { ...formOnly.collections.comments, on: { chatgpt: { none: true, reason: "A made-up reason." } } } } }, copy: "chatgpt", host: "chatgpt", files: FILES, routes: host.routes });
  p.site.env.hostRowWrites = true;
  assert.equal(await p.site.hostWriter("comments"), null);
});

test("the writer opens the outbox under the Site's opaque account, never the host id", async () => {
  const host = fakeSite();
  const { writer, accounts } = await writerOn(host);
  assert.ok(writer);
  assert.equal(accounts.length, 1);
  assert.match(accounts[0], /^[0-9a-f]{64}$/);
  assert.ok(!accounts[0].includes("u_fake_writer1"));
});

test("a Site with no signed-in reader, or with no database binding, gives no writer and stores nothing", async () => {
  const signedOut = fakeSite({ reader: null });
  assert.equal((await writerOn(signedOut)).writer, null);
  assert.deepEqual(signedOut.rows(), []);
  const unbound = fakeSite({ db: false });
  assert.equal((await writerOn(unbound)).writer, null);
});

test("two submissions with one mutation id store one row", async () => {
  const host = fakeSite();
  const { writer } = await writerOn(host, { ids: ["mut-fake-dup1"] });
  const kept = await writer.write({ book: "dune", text: "A made-up comment." });
  // The same write delivered again, as a second tab without Web Locks would.
  const again = await host.routes["/api/write"]({
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ collection: "comments", kind: "append", mutation: kept.mutation, fields: { book: "dune", text: "A made-up comment.", _schema: 1 } }),
  });
  assert.equal((await again.json()).applied, false);
  assert.equal(host.rows().length, 1);
  assert.equal(await writer.sent(kept.mutation), true);
});

test("two distinct writes store two rows, each bound to the host's writer", async () => {
  const host = fakeSite();
  const { writer } = await writerOn(host, { ids: ["mut-fake-a1", "mut-fake-a2"] });
  await writer.write({ book: "dune", text: "A first made-up comment." });
  await writer.write({ book: "dune", text: "A second made-up comment." });
  assert.deepEqual(host.rows().map((r) => [r.id, r.member_id]), [
    ["mut-fake-a1", "u_fake_writer1"],
    ["mut-fake-a2", "u_fake_writer1"],
  ]);
});

test("a retry after a lost reply stores one row", async () => {
  const host = fakeSite();
  const { writer } = await writerOn(host, { ids: ["mut-fake-lost1"] });
  host.lose = 1;
  const kept = await writer.write({ book: "dune", text: "A made-up comment." });
  assert.equal(host.rows().length, 1, "the first delivery reached the route");
  assert.equal(await writer.sent(kept.mutation), false, "the page never heard, so the write stays");
  await writer.local.flush();
  assert.equal(host.writes, 2);
  assert.equal(host.rows().length, 1);
  assert.equal(await writer.sent(kept.mutation), true);
});

test("a write the page sends never names its writer, and a forged header is dropped", async () => {
  const host = fakeSite();
  const { writer, fetch } = await writerOn(host, { ids: ["mut-fake-f1"] });
  await writer.write({ book: "dune", text: "A made-up comment.", author: "u_fake_other" });
  const call = fetch.calls.find((c) => c.url.endsWith("/api/write"));
  const body = JSON.parse(call.init.body);
  assert.deepEqual(Object.keys(body).sort(), ["at", "base", "collection", "fields", "id", "kind", "mutation"]);
  assert.deepEqual(body.fields, { book: "dune", text: "A made-up comment.", _schema: 1 });
  assert.equal(host.rows()[0].member_id, "u_fake_writer1");
});

test("a write the Site refuses stays in the outbox, marked, with no host text beyond a short code", async () => {
  const host = fakeSite();
  const { writer } = await writerOn(host, { ids: ["mut-fake-r1"] });
  const kept = await writer.write({ book: "dune", text: "x".repeat(4001) });
  const [left] = await writer.local.list();
  assert.equal(left.mutation, kept.mutation);
  assert.equal(left.refused.ok, false);
  assert.ok(left.refused.error.length <= 200);
  assert.deepEqual(host.rows(), []);
});

test("a write the Site cannot store yet stays to be sent again", async () => {
  const host = fakeSite();
  const { writer } = await writerOn(host, { ids: ["mut-fake-u1"] });
  host.db = null;
  const kept = await writer.write({ book: "dune", text: "A made-up comment." });
  const [left] = await writer.local.list();
  assert.equal(left.mutation, kept.mutation);
  assert.equal(left.refused, undefined, "a 503 is not a refusal");
});

test("the rows two readers' pages wrote are the recorded pull fixture", async () => {
  const host = fakeSite();
  const one = await writerOn(host, { ids: ["mut-fake-page-1", "mut-fake-page-2"] });
  await one.writer.write({ book: "dune", text: "A made-up comment from the page." });
  host.lose = 1; // the second write's answer is lost, and the retry stores it once
  await one.writer.write({ book: "dune", text: "A second made-up comment." });
  await one.writer.local.flush();
  host.reader = "u_fake_writer2";
  const two = await writerOn(host, { ids: ["mut-fake-page-3"] });
  await two.writer.write({ book: "emma", text: "Another reader's made-up comment." });

  const columns = ["collection", "id", "member_id", "member_name", "data", "created_at", "updated_at", "schema", "mutation", "version", "seq"];
  const rows = host.rows().map((r) => Object.fromEntries(columns.map((c) => [c, r[c]])));
  assert.equal(rows.length, 3);
  const result = {
    content: [{ type: "text", text: "Rows from table rows." }],
    structuredContent: {
      project_id: "appgprj_0001",
      binding_name: "DB",
      table_name: "rows",
      columns,
      rows,
      limit: 25,
      offset: 0,
      has_more: false,
      model_projection: { truncated: false, truncated_values: 0, omitted_columns: 0, omitted_rows: 0, next_offset: null },
    },
    isError: false,
  };
  const text = `${JSON.stringify(result)}\n`;
  if (process.env.SITESYNC_WRITE_FIXTURES === "1") writeFileSync(FIXTURE, text);
  assert.equal(readFileSync(FIXTURE, "utf8"), text, "run with SITESYNC_WRITE_FIXTURES=1 to record it again");
});
