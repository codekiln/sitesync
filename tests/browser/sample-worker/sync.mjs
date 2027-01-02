// A sample route a ChatGPT Site's Worker could serve to keep the host's half
// of the offline-sync contract: POST /api/write and GET /api/changes, as
// docs/adapters.md, "The offline write and read routes", describes them.
//
// It is a sample for the conformance fixture, not a tested host
// integration. It runs only on this machine, under serve.mjs, against a
// stand-in for D1 built on Node's own SQLite, and with made-up accounts.
// Passing the fixture shows the route keeps the contract; it says nothing
// about how a real ChatGPT Site runs it.
//
// Identity: the route takes the writer only from the
// `oai-authenticated-user-id` header, which a ChatGPT Site adds for a
// signed-in visitor. It never reads a writer from the request body or from
// any value the reader controls. Under serve.mjs that header is synthetic:
// serve.mjs drops any `oai-` header the browser sent and sets it from the
// test page's made-up account. In production the identity must come from
// the host's own sign-in, never from the page.
//
// Each row belongs to its writer. A repeated mutation id is looked up only
// among the writer's own mutations, a writer changes only their own rows,
// and a reader reads another reader's rows only in a collection the
// manifest makes shared (see routeCollections). The route writes nothing to
// a log, so no reader's text or id leaves the request.
//
// Wire it into a Site's server entry:
//
//   import { makeSyncRoute, routeCollections } from "./sync.mjs";
//   const sync = makeSyncRoute({ collections: routeCollections(MANIFEST, "chatgpt") });
//   export default {
//     fetch(request, env) {
//       if (new URL(request.url).pathname.startsWith("/api/")) return sync(request, env);
//       ...
//     },
//   };

/** The largest write body, in bytes. */
export const MAX_BODY_BYTES = 64 << 10;
/** The longest text value in a row's fields, and the most fields. */
export const MAX_TEXT = 4000;
export const MAX_FIELDS = 50;
/** The most rows one read answers. */
export const MAX_LIMIT = 1000;
/** The longest author id or name the route stores. */
const MAX_AUTHOR = 256;

const ID = /^[A-Za-z0-9_-]{1,64}$/;
const WRITE_KEYS = new Set(["collection", "kind", "mutation", "id", "base", "at", "fields"]);

// The documented `rows` table, with four columns added: `mutation`, the
// write that last set the row; `version`, which a `state` write is checked
// against; `seq`, the row's place in the store's sequence; and `schema`.
// `sitesync-chatgpt` reads a table with these columns the same as one
// without them (crates/sitesync-chatgpt/tests/fixtures). A Site whose
// `rows` table already exists adds them with a migration instead.
const CREATE = [
  `CREATE TABLE IF NOT EXISTS rows (
  collection TEXT NOT NULL, id TEXT NOT NULL,
  member_id TEXT NOT NULL, member_name TEXT NOT NULL DEFAULT '',
  data TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  schema INTEGER, mutation TEXT NOT NULL,
  version INTEGER NOT NULL, seq INTEGER NOT NULL,
  PRIMARY KEY (collection, id)
)`,
  `CREATE INDEX IF NOT EXISTS rows_seq ON rows (collection, seq)`,
  // Each applied mutation id, under the writer who sent it, and the row as
  // that write left it. Another writer's id is never found here.
  `CREATE TABLE IF NOT EXISTS sitesync_mutations (
  member_id TEXT NOT NULL, mutation TEXT NOT NULL, row TEXT NOT NULL,
  PRIMARY KEY (member_id, mutation)
)`,
  // The store's identity, chosen once when the database is first used. A
  // copy published again to a new Site gets a new one, so its old cursors
  // are refused.
  `CREATE TABLE IF NOT EXISTS sitesync_store (store TEXT NOT NULL)`,
  `INSERT INTO sitesync_store (store) SELECT lower(hex(randomblob(16)))
   WHERE NOT EXISTS (SELECT 1 FROM sitesync_store)`,
];

// The next place in the sequence. Rows are never deleted, and each write is
// one statement, which D1 runs one at a time, so the sequence only grows.
const NEXT_SEQ = `(SELECT COALESCE(MAX(seq), 0) + 1 FROM rows)`;

// A new row. For an `append` row the id is the mutation id, so a repeated
// delivery hits the same key and changes nothing. A new `state` row (no
// base) is added only when no row has that id yet.
const INSERT = `INSERT INTO rows
  (collection, id, member_id, member_name, data, schema, created_at, updated_at, mutation, version, seq)
VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, 1, ${NEXT_SEQ})
ON CONFLICT (collection, id) DO NOTHING`;

// A changed `state` row, applied only while the row still has the version
// its writer saw, and only to a row that writer wrote.
const UPDATE = `UPDATE rows
SET member_name = ?4, data = ?5, schema = ?6, updated_at = ?7, mutation = ?8,
    version = version + 1, seq = ${NEXT_SEQ}
WHERE collection = ?1 AND id = ?2 AND member_id = ?3 AND version = ?9`;

// Record the mutation id under its writer with the row as the write left
// it, in the same batch, and only when the row now carries this mutation
// and belongs to this writer.
const RECORD = `INSERT INTO sitesync_mutations (member_id, mutation, row)
SELECT ?4, ?1, json_object('collection', collection, 'id', id, 'mutation', mutation,
  'member_id', member_id, 'member_name', member_name, 'data', data,
  'created_at', created_at, 'version', version, 'seq', seq)
FROM rows WHERE collection = ?2 AND id = ?3 AND mutation = ?1 AND member_id = ?4
ON CONFLICT (member_id, mutation) DO NOTHING`;

const APPLIED = `SELECT row FROM sitesync_mutations WHERE member_id = ?1 AND mutation = ?2`;

const COLUMNS = `collection, id, mutation, member_id, member_name, data, created_at, version, seq`;

function json(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

const refuse = (status, error) => json(status, { ok: false, error });

/** A stored row as the contract answers it. */
function answerRow(r) {
  const author = { id: r.member_id };
  if (r.member_name) author.name = r.member_name;
  return {
    collection: r.collection,
    id: r.id,
    mutation: r.mutation,
    author,
    at: r.created_at,
    fields: JSON.parse(r.data),
    version: r.version,
    seq: r.seq,
  };
}

/** The signed-in writer, from the host's headers alone, or null. */
function writer(request) {
  const id = request.headers.get("oai-authenticated-user-id");
  if (!id || id.length > MAX_AUTHOR) return null;
  let name = "";
  try {
    name = decodeURIComponent(request.headers.get("oai-authenticated-user-full-name") || "");
  } catch {
    name = "";
  }
  return { id, name: name.slice(0, MAX_AUTHOR) };
}

/**
 * The collections a reader may write on `copy`, for makeSyncRoute: each
 * collection whose entry on the copy is `write`, with its kind and whether
 * its rows are shared. A collection's rows are shared, so every signed-in
 * reader reads them, unless the manifest keeps them private: in a site with
 * `data`, a collection without `publish: true` is private, and a reader
 * reads only their own rows of it.
 */
export function routeCollections(manifest, copy) {
  const out = {};
  const hasData = Object.hasOwn(manifest, "data");
  for (const [name, c] of Object.entries(manifest.collections || {})) {
    if (!c || !c.on || c.on[copy] !== "write") continue;
    if (c.kind !== "append" && c.kind !== "state") continue;
    out[name] = { kind: c.kind, shared: !hasData || c.publish === true };
  }
  return out;
}

/**
 * `options.collections` as the route keeps it: each name to {kind, shared}.
 * A bare "append" or "state" is a private collection, so a reader sees
 * only their own rows unless the collection says `shared: true`.
 */
function collectionsOf(given) {
  const out = {};
  for (const [name, v] of Object.entries(given || {})) {
    const c = typeof v === "string" ? { kind: v, shared: false } : v;
    if (!c || (c.kind !== "append" && c.kind !== "state")) throw new Error(`sync.mjs: collection ${name} has no kind`);
    out[name] = { kind: c.kind, shared: c.shared === true };
  }
  return out;
}

/** Check one write's body: the write, or a refusal's message. */
function checkWrite(o, collections) {
  if (!o || typeof o !== "object" || Array.isArray(o)) return "the body is not a JSON object";
  for (const k of Object.keys(o)) if (!WRITE_KEYS.has(k)) return `a write has the unknown key ${k}`;
  const { collection, kind, mutation, fields } = o;
  if (typeof collection !== "string" || !Object.hasOwn(collections, collection)) return "no such collection";
  if (kind !== "append" && kind !== "state") return "a write's kind is not append or state";
  if (kind !== collections[collection].kind) return `collection ${collection} takes ${collections[collection].kind} writes, not ${kind}`;
  if (typeof mutation !== "string" || !ID.test(mutation)) return "a write's mutation is not an id";
  let id = o.id;
  if (kind === "append") {
    if (id !== undefined && id !== null && id !== mutation) return "an append write's id is not its mutation id";
    if (o.base !== undefined && o.base !== null) return "an append write carries no base";
    id = mutation;
  } else if (typeof id !== "string" || !ID.test(id)) return "a state write's id is not an id";
  const base = o.base ?? null;
  if (base !== null && !(Number.isSafeInteger(base) && base >= 1)) return "a write's base is not a positive version";
  if (o.at !== undefined && o.at !== null && typeof o.at !== "string") return "a write's at is not text";
  if (!fields || typeof fields !== "object" || Array.isArray(fields)) return "a write's fields is not an object";
  const keys = Object.keys(fields);
  if (keys.length > MAX_FIELDS) return "a write has too many fields";
  for (const k of keys) {
    const v = fields[k];
    if (k === "_schema") {
      if (!(Number.isSafeInteger(v) && v >= 1)) return "a write's _schema is not a positive integer";
    } else if (typeof v === "string") {
      if (v.length > MAX_TEXT) return `field ${k} is longer than ${MAX_TEXT} characters`;
    } else if (v !== null && typeof v !== "number" && typeof v !== "boolean") {
      return `field ${k} is not text, a number, true, false or null`;
    }
  }
  const { _schema: schema = null, ...data } = fields;
  return { collection, kind, mutation, id, base, data, schema };
}

/** The store's identity and the last place in its sequence. */
async function storeTop(db) {
  return db.prepare(`SELECT store, (SELECT COALESCE(MAX(seq), 0) FROM rows) AS top FROM sitesync_store`).first();
}

/**
 * Make the route. `options.collections` maps each collection a reader may
 * write to its kind, "append" or "state", from the site's manifest;
 * `options.database` names the D1 binding (default "DB"). `deps.now`
 * lets a test fix the time the route stamps.
 */
export function makeSyncRoute(options, deps = {}) {
  const collections = collectionsOf(options.collections);
  const binding = options.database || "DB";
  const now = deps.now || (() => new Date().toISOString().replace(/\.\d{3}Z$/, "Z"));
  const created = new WeakSet();

  async function ready(env) {
    const db = env[binding];
    if (!db) return null;
    if (!created.has(db)) {
      await db.batch(CREATE.map((s) => db.prepare(s)));
      created.add(db);
    }
    return db;
  }

  async function write(request, env) {
    const who = writer(request);
    if (!who) return refuse(401, "sign_in_required");
    const url = new URL(request.url);
    if (request.headers.get("origin") !== url.origin) return refuse(403, "forbidden");
    const type = (request.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
    if (type !== "application/json") return refuse(403, "forbidden");
    const raw = await request.text();
    if (new TextEncoder().encode(raw).length > MAX_BODY_BYTES) return refuse(413, "too_large");
    let body;
    try {
      body = JSON.parse(raw);
    } catch {
      return refuse(400, "the body is not JSON");
    }
    const w = checkWrite(body, collections);
    if (typeof w === "string") return refuse(400, w);
    const db = await ready(env);
    if (!db) return refuse(503, "not_configured");

    // A mutation id this writer already applied: success, and the row as it
    // was left. Another writer's use of the same id is not found here.
    const done = await db.prepare(APPLIED).bind(who.id, w.mutation).first();
    if (done) return json(200, { ok: true, applied: false, row: answerRow(JSON.parse(done.row)) });

    const at = now();
    const values = [w.collection, w.id, who.id, who.name, JSON.stringify(w.data), w.schema, at, w.mutation];
    const change = w.kind === "state" && w.base !== null
      ? db.prepare(UPDATE).bind(...values, w.base)
      : db.prepare(INSERT).bind(...values);
    const [result] = await db.batch([change, db.prepare(RECORD).bind(w.mutation, w.collection, w.id, who.id)]);

    if (result.meta.changes === 1) {
      const left = await db.prepare(APPLIED).bind(who.id, w.mutation).first();
      return json(200, { ok: true, applied: true, row: answerRow(JSON.parse(left.row)) });
    }
    const current = await db.prepare(`SELECT ${COLUMNS} FROM rows WHERE collection = ?1 AND id = ?2`).bind(w.collection, w.id).first();
    const own = current !== null && current.member_id === who.id;
    // An append row's id is its mutation id, so this writer's row with that
    // id is this write, delivered again to a store that has forgotten its
    // mutation ids.
    if (w.kind === "append" && own) return json(200, { ok: true, applied: false, row: answerRow(current) });
    // The row changed since its writer saw it, a new row's id is taken, or
    // the row is another writer's. The answer shows the row only when this
    // reader may read it.
    const visible = current !== null && (own || collections[w.collection].shared);
    return json(409, { ok: false, conflict: true, row: visible ? answerRow(current) : null });
  }

  async function account(request, env) {
    const who = writer(request);
    if (!who) return refuse(401, "sign_in_required");
    const db = await ready(env);
    if (!db) return refuse(503, "not_configured");
    // An opaque id for the page's local store: a hash of the store and the
    // reader's host id, so the page never holds the host id itself.
    const { store } = await storeTop(db);
    const bytes = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`${store}\n${who.id}`)));
    return json(200, { ok: true, account: [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("") });
  }

  async function changes(request, env) {
    const who = writer(request);
    if (!who) return refuse(401, "sign_in_required");
    const url = new URL(request.url);
    const q = url.searchParams;
    const collection = q.get("collection");
    if (!collection || !Object.hasOwn(collections, collection)) return refuse(400, "no such collection");
    let limit = 100;
    if (q.has("limit")) {
      limit = /^\d{1,4}$/.test(q.get("limit")) ? Number(q.get("limit")) : 0;
      if (limit < 1 || limit > MAX_LIMIT) return refuse(400, `the limit is not 1 to ${MAX_LIMIT}`);
    }
    const db = await ready(env);
    if (!db) return refuse(503, "not_configured");
    const { store, top } = await storeTop(db);
    let after = 0;
    const cursor = q.get("after");
    if (cursor) {
      const cut = cursor.lastIndexOf(":");
      const pos = cursor.slice(cut + 1);
      if (cut < 1 || !/^\d{1,15}$/.test(pos)) return refuse(400, "the cursor is malformed");
      // A cursor names the store it came from; one from another store, or
      // past this store's end, is refused, so the page reads from the start.
      if (cursor.slice(0, cut) !== store || Number(pos) > top) {
        return json(409, { ok: false, stale_cursor: true, store });
      }
      after = Number(pos);
    }
    // A private collection's reader reads only their own rows.
    const owner = collections[collection].shared ? null : who.id;
    const { results } = await db
      .prepare(`SELECT ${COLUMNS} FROM rows WHERE collection = ?1 AND seq > ?2 AND (?4 IS NULL OR member_id = ?4) ORDER BY seq LIMIT ?3`)
      .bind(collection, after, limit + 1, owner)
      .all();
    const more = results.length > limit;
    const rows = results.slice(0, limit);
    const last = rows.length ? rows[rows.length - 1].seq : after;
    return json(200, { ok: true, rows: rows.map(answerRow), cursor: `${store}:${last}`, more });
  }

  return async function route(request, env) {
    const path = new URL(request.url).pathname;
    if (path === "/api/write") return request.method === "POST" ? write(request, env) : refuse(405, "method_not_allowed");
    if (path === "/api/changes") return request.method === "GET" ? changes(request, env) : refuse(405, "method_not_allowed");
    if (path === "/api/account") return request.method === "GET" ? account(request, env) : refuse(405, "method_not_allowed");
    return refuse(404, "not_found");
  };
}
