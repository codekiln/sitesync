// Runs the sample ChatGPT Site Worker route, sync.mjs, on this machine, so
// the offline-sync conformance fixture can run against it as it runs
// against sitesync-fake-sync-host:
//
//   node tests/browser/sample-worker/serve.mjs [--port N] [--site DIR] [--rows DIR]
//
// It listens on 127.0.0.1 only and prints `{"listening":"http://127.0.0.1:<port>"}`
// before it serves, as the fake host does. It stands in for the parts of a
// ChatGPT Site the route does not do itself, and only for this fixture:
//
// - Sign-in. The test page names its made-up account in `x-fake-author`.
//   This runner drops every `oai-` header the browser sent and sets
//   `oai-authenticated-user-id` from that made-up account, so the route
//   reads its writer from a host header, as it would on a Site. The mapping
//   is synthetic: on a real host the identity must come from the host's own
//   sign-in, never from a header, body or value the reader controls.
// - D1. `env.DB` is the stand-in in d1.mjs, on Node's own SQLite.
// - Static files. Any GET outside `/api/` serves a file from `--site DIR`,
//   so the page and the route share one origin on `localhost`.
// - The fixture's switches, through `POST /api/control`, with the names the
//   fake host uses: `drop_answers` and `deliver_twice` act on the network,
//   between the browser and the route; `change` sends the route a `state`
//   write as the row's own author, as a second device would; `new_store`
//   moves the rows to a new database in sequence order, as `plan --restore`
//   refills a new Site, and forgets every mutation id; and `break` runs a
//   copy of sync.mjs with one rule broken on purpose (see BREAKS below).
// - With `--rows DIR`, each write rewrites `DIR/<collection>.jsonl` from
//   the `rows` table, in the form `sitesync-fake-adapter` serves, so a
//   `sitesync pull` through the fake adapter reads what the page wrote.
//
// It answers no upload: whether a ChatGPT Site takes one is unknown, and the
// contract cases send none. Every account and row is made up.
import { createServer } from "node:http";
import { mkdirSync, readFileSync, realpathSync, renameSync, statSync, writeFileSync } from "node:fs";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { FakeD1 } from "./d1.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const SOURCE = readFileSync(join(here, "sync.mjs"), "utf8");

// The test page's collections, as its manifest would give them to the route.
const COLLECTIONS = { messages: { kind: "append", shared: true }, settings: { kind: "state", shared: true } };

const ID = /^[A-Za-z0-9_-]{1,64}$/;
const MAX_BODY = 1 << 20;

// Each way the fixture breaks the route on purpose: exact text in sync.mjs
// and what replaces it. Each text must occur once, so a change to sync.mjs
// that moves it stops this runner instead of leaving the route unbroken.
const BREAKS = {
  // The route forgets mutation ids: it skips the record of applied ids and
  // files each append delivery under a new row id.
  apply_twice: [
    ["if (done) return", "if (false) return"],
    ["    id = mutation;\n", "    id = crypto.randomUUID();\n"],
  ],
  // The route ignores the cursor and reads from the start.
  read_from_start: [[".bind(collection, after, limit + 1, owner)", ".bind(collection, 0, limit + 1, owner)"]],
  // The route reads a cursor from another store as its own.
  accept_any_store: [["cursor.slice(0, cut) !== store || ", ""]],
  // The route applies a `state` write whatever version it names.
  ignore_base: [["AND version = ?9", "AND ?9 = ?9"]],
  // The route keeps only the writer's newest `append` row: before adding
  // one, it deletes the writer's other rows in that collection, as a page
  // that writes the reader's whole document from an old snapshot would.
  append_replaces: [
    [
      "    const [result] = await db.batch([",
      "    if (w.kind === \"append\") await db.prepare(`DELETE FROM rows WHERE collection = ?1 AND member_id = ?2`).bind(w.collection, who.id).run();\n    const [result] = await db.batch([",
    ],
  ],
};

async function loadRoute(rule) {
  let src = SOURCE;
  for (const [from, to] of BREAKS[rule] || []) {
    const n = src.split(from).length - 1;
    if (n !== 1) throw new Error(`break ${rule}: ${JSON.stringify(from)} occurs ${n} times in sync.mjs, not once`);
    src = src.replace(from, to);
  }
  const mod = await import(`data:text/javascript;base64,${Buffer.from(src).toString("base64")}`);
  return mod.makeSyncRoute({ collections: COLLECTIONS });
}

function args() {
  const o = { port: 0, site: null, rows: null };
  const a = process.argv.slice(2);
  for (let i = 0; i < a.length; i += 2) {
    const v = a[i + 1];
    if (v === undefined) usage(`${a[i]} needs a value`);
    if (a[i] === "--port") o.port = Number(v);
    else if (a[i] === "--site") o.site = realpathSync(resolve(v));
    else if (a[i] === "--rows") o.rows = resolve(v);
    else usage(`unknown argument ${a[i]}`);
  }
  return o;
}

function usage(problem) {
  console.error(`serve.mjs: ${problem}\nusage: serve.mjs [--port N] [--site DIR] [--rows DIR]`);
  process.exit(2);
}

const opts = args();
const state = {
  db: new FakeD1(),
  route: await loadRoute("none"),
  broken: "none",
  drop_answers: 0,
  deliver_twice: 0,
};

const send = (res, status, body, type = "application/json") => {
  res.writeHead(status, { "content-type": type, connection: "close" });
  res.end(Buffer.isBuffer(body) ? body : `${JSON.stringify(body)}\n`);
};

const COLUMNS = `collection, id, mutation, member_id, member_name, data, schema, created_at, updated_at, version, seq`;

/** Rewrite the `--rows` file of `collection` from the rows table. */
function exportRows(collection) {
  if (!opts.rows || !Object.hasOwn(COLLECTIONS, collection)) return;
  let rows = [];
  try {
    rows = state.db.rows(`SELECT ${COLUMNS} FROM rows WHERE collection = ? ORDER BY seq`, collection);
  } catch {
    // No rows table yet: the route has not been called.
  }
  const body = rows
    .map((r) => {
      const author = { id: r.member_id };
      if (r.member_name) author.name = r.member_name;
      const fields = Object.fromEntries(Object.entries(JSON.parse(r.data)).filter(([k]) => !k.startsWith("_")));
      return `${JSON.stringify({ id: r.id, at: r.created_at, author, fields })}\n`;
    })
    .join("");
  mkdirSync(opts.rows, { recursive: true });
  const part = join(opts.rows, `.${collection}.jsonl.part`);
  writeFileSync(part, body);
  renameSync(part, join(opts.rows, `${collection}.jsonl`));
}

/** The request the route sees: the browser's, with the host's sign-in headers in place of the page's. */
function toRouteRequest(req, body, origin) {
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) {
    const name = k.toLowerCase();
    if (name.startsWith("oai-") || name.startsWith("x-fake-author")) continue;
    if (["host", "connection", "content-length", "transfer-encoding", "keep-alive", "upgrade", "expect"].includes(name)) continue;
    headers.set(name, Array.isArray(v) ? v.join(", ") : v);
  }
  const account = req.headers["x-fake-author"];
  if (typeof account === "string" && ID.test(account)) headers.set("oai-authenticated-user-id", account);
  const name = req.headers["x-fake-author-name"];
  if (typeof name === "string") headers.set("oai-authenticated-user-full-name", encodeURIComponent(name));
  const init = { method: req.method, headers };
  if (body.length && req.method !== "GET" && req.method !== "HEAD") init.body = body;
  return new Request(`${origin}${req.url}`, init);
}

async function relay(res, answer) {
  const bytes = Buffer.from(await answer.arrayBuffer());
  res.writeHead(answer.status, { "content-type": answer.headers.get("content-type") || "application/json", connection: "close" });
  res.end(bytes);
}

async function api(req, res, body, origin) {
  const env = { DB: state.db };
  const isWrite = req.method === "POST" && req.url.split("?")[0] === "/api/write";
  let answer = await state.route(toRouteRequest(req, body, origin), env);
  if (isWrite && state.deliver_twice > 0) {
    state.deliver_twice--;
    answer = await state.route(toRouteRequest(req, body, origin), env);
  }
  if (isWrite) {
    try {
      exportRows(JSON.parse(body.toString()).collection);
    } catch {
      // A body that is not JSON was refused by the route.
    }
  }
  if (isWrite && state.drop_answers > 0) {
    state.drop_answers--;
    req.socket.destroy();
    return;
  }
  await relay(res, answer);
}

function switches() {
  return {
    ok: true,
    drop_answers: state.drop_answers,
    deliver_twice: state.deliver_twice,
    break: state.broken,
  };
}

/** Change a `state` row through the route, as its author's second device would. */
async function changeRow(c, origin) {
  const keys = Object.keys(c || {});
  if (keys.length !== 3 || !ID.test(c.collection) || !ID.test(c.id) || !c.fields || typeof c.fields !== "object") {
    return [400, "change needs a collection, an id and a fields object"];
  }
  if (COLLECTIONS[c.collection]?.kind !== "state") return [400, `change needs a state collection, not ${c.collection}`];
  let row;
  try {
    [row] = state.db.rows(`SELECT member_id, member_name, version FROM rows WHERE collection = ? AND id = ?`, c.collection, c.id);
  } catch {
    row = undefined;
  }
  if (!row) return [404, `no row ${c.id} in ${c.collection}`];
  const headers = { "content-type": "application/json", origin, "oai-authenticated-user-id": row.member_id };
  if (row.member_name) headers["oai-authenticated-user-full-name"] = encodeURIComponent(row.member_name);
  const answer = await state.route(
    new Request(`${origin}/api/write`, {
      method: "POST",
      headers,
      body: JSON.stringify({ collection: c.collection, kind: "state", mutation: `second-device-${crypto.randomUUID()}`, id: c.id, base: row.version, fields: c.fields }),
    }),
    { DB: state.db },
  );
  if (answer.status !== 200) return [500, `the route refused the change: ${answer.status} ${await answer.text()}`];
  exportRows(c.collection);
  return null;
}

/** Move every row to a new database, numbered again in sequence order, as a restore to a new Site. */
async function newStore(origin) {
  const old = state.db;
  let rows = [];
  try {
    rows = old.rows(`SELECT ${COLUMNS} FROM rows ORDER BY seq`);
  } catch {
    // No rows table yet.
  }
  const db = new FakeD1();
  // The route creates its tables and a new store identity on first use.
  await state.route(
    new Request(`${origin}/api/changes?collection=${Object.keys(COLLECTIONS)[0]}`, { headers: { "oai-authenticated-user-id": "runner-fake" } }),
    { DB: db },
  );
  const insert = db.prepare(`INSERT INTO rows (${COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)`);
  await db.batch(rows.map((r, i) => insert.bind(r.collection, r.id, r.mutation, r.member_id, r.member_name, r.data, r.schema, r.created_at, r.updated_at, r.version, i + 1)));
  state.db = db;
  old.close();
}

async function control(req, res, body, origin) {
  if (req.method === "GET") return send(res, 200, switches());
  let o;
  try {
    o = JSON.parse(body.toString());
  } catch {
    return send(res, 400, { ok: false, error: "the body is not JSON" });
  }
  if (!o || typeof o !== "object" || Array.isArray(o)) return send(res, 400, { ok: false, error: "the body is not a JSON object" });
  const count = (v) => Number.isInteger(v) && v >= 0 && v <= 1000;
  // Check every switch before setting any, so a bad call changes nothing.
  for (const [k, v] of Object.entries(o)) {
    const good =
      ((k === "drop_answers" || k === "deliver_twice") && count(v)) ||
      (k === "new_store" && typeof v === "boolean") ||
      (k === "break" && (v === "none" || Object.hasOwn(BREAKS, v))) ||
      k === "change";
    if (!good) return send(res, 400, { ok: false, error: `${k} is not a switch, or its value is wrong` });
  }
  if ("drop_answers" in o) state.drop_answers = o.drop_answers;
  if ("deliver_twice" in o) state.deliver_twice = o.deliver_twice;
  if ("break" in o) {
    state.route = await loadRoute(o.break);
    state.broken = o.break;
  }
  if ("change" in o) {
    const err = await changeRow(o.change, origin);
    if (err) return send(res, err[0], { ok: false, error: err[1] });
  }
  if (o.new_store === true) await newStore(origin);
  return send(res, 200, switches());
}

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".txt": "text/plain; charset=utf-8",
};

/** Serve a file from the site folder; a path out of it is refused. */
function file(res, path) {
  const missing = () => send(res, 404, { ok: false, error: "no such file" });
  if (!opts.site) return send(res, 404, { ok: false, error: "the runner serves no files without --site" });
  const rel = path.replace(/^\/+/, "");
  if (rel.split("/").some((s) => s === ".." || s === "." || s.startsWith(".")) || /[\\%\0]/.test(rel)) return missing();
  let p = join(opts.site, rel);
  try {
    if (rel === "" || rel.endsWith("/") || statSync(p).isDirectory()) p = join(p, "index.html");
    const real = realpathSync(p);
    if (!real.startsWith(`${opts.site}/`) || !statSync(real).isFile()) return missing();
    send(res, 200, readFileSync(real), TYPES[extname(real)] || "application/octet-stream");
  } catch {
    missing();
  }
}

const server = createServer((req, res) => {
  const chunks = [];
  let size = 0;
  req.on("data", (c) => {
    size += c.length;
    if (size > MAX_BODY) {
      send(res, 413, { ok: false, error: "too_large" });
      req.destroy();
    } else chunks.push(c);
  });
  req.on("end", async () => {
    if (size > MAX_BODY) return;
    const body = Buffer.concat(chunks);
    const origin = `http://${req.headers.host || `127.0.0.1:${server.address().port}`}`;
    const path = req.url.split("?")[0];
    try {
      if (path === "/api/control") await control(req, res, body, origin);
      else if (path.startsWith("/api/")) await api(req, res, body, origin);
      else if (req.method === "GET") file(res, path);
      else send(res, 405, { ok: false, error: "method_not_allowed" });
    } catch (e) {
      console.error(`serve.mjs: ${e.stack || e}`);
      if (!res.headersSent) send(res, 500, { ok: false, error: String(e.message || e) });
    }
  });
});

server.listen(opts.port, "127.0.0.1", () => {
  console.log(JSON.stringify({ listening: `http://127.0.0.1:${server.address().port}` }));
});
