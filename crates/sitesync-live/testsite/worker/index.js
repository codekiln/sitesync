// The test site's Worker for its ChatGPT copy: plain JavaScript with no
// build step. It serves the page and keeps readers' rows in the D1 table
// `rows`, in the layout docs/adapters.md describes. A row's author comes
// only from the header Sites adds for a signed-in visitor.
const PAGE = "__PAGE__";
const COLLECTIONS = ["notes", "marks"];
const MAX_FIELD = 200;

function json(body, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8" },
  });
}

async function addRow(request, env) {
  const member = request.headers.get("oai-authenticated-user-id");
  if (!member) return json({ error: "sign in to write a row" }, 401);
  let name = request.headers.get("oai-authenticated-user-full-name") || "";
  try {
    name = decodeURIComponent(name);
  } catch {
    name = "";
  }
  const body = await request.json().catch(() => null);
  if (!body || !COLLECTIONS.includes(body.collection)) return json({ error: "unknown collection" }, 400);
  if (typeof body.id !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(body.id)) return json({ error: "bad id" }, 400);
  const fields = body.fields;
  if (!fields || typeof fields !== "object" || Array.isArray(fields)) return json({ error: "bad fields" }, 400);
  for (const v of Object.values(fields)) {
    if (typeof v !== "string" || v.length > MAX_FIELD) return json({ error: "bad field" }, 400);
  }
  const now = new Date().toISOString();
  await env.DB.prepare(
    "INSERT INTO rows (collection, id, member_id, member_name, data, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?) " +
      "ON CONFLICT (collection, id) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at " +
      "WHERE rows.member_id = excluded.member_id",
  )
    .bind(body.collection, body.id, member, name.slice(0, MAX_FIELD), JSON.stringify(fields), now, now)
    .run();
  return json({ ok: true });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/rows" && request.method === "POST") return addRow(request, env);
    if (url.pathname === "/" || url.pathname === "/index.html") {
      return new Response(PAGE, { headers: { "content-type": "text/html; charset=utf-8" } });
    }
    return new Response("Not found", { status: 404 });
  },
};
