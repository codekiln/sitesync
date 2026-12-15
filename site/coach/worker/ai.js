// The reference route a ChatGPT Site's own server code serves for an `ai`
// feature: POST /sitesync/ai/<feature> with {"messages": [...]}.
//
// The Site's owner keeps an OpenAI API key as the Site secret
// OPENAI_API_KEY and pays for every call. sitesync never sets, reads or
// holds that key; only this route, running on the Site, reads it from
// `env`. The route takes only a conversation: the instructions, the model,
// the output limit, the readers' tips and the spend limits all come from
// the build. See docs/abilities.md, "The ChatGPT route".
//
// Wire it into the Site's server entry:
//
//   import { makeAiRoute } from "./ai.js";
//   const ai = makeAiRoute(BUILD);           // BUILD comes from the site's build
//   export default {
//     fetch(request, env) {
//       if (new URL(request.url).pathname.startsWith("/sitesync/ai/")) return ai(request, env);
//       ...
//     },
//   };

import { untrustedBlock } from "../../shared/sitesync.js";

export const MAX_MESSAGES = 40;
export const MAX_MESSAGE_CHARS = 2000;
/** The largest request body: 40 messages of 2,000 characters, with room for JSON. */
export const MAX_BODY_BYTES = 128 << 10;

const TABLE = "sitesync_ai_calls";

const CREATE = `CREATE TABLE IF NOT EXISTS ${TABLE} (
  feature TEXT NOT NULL,
  reader TEXT NOT NULL,
  hour INTEGER NOT NULL,
  day INTEGER NOT NULL
)`;

// One statement reserves a call against both limits, so two requests at
// the limit cannot both pass: the insert happens only when the counts it
// reads are under the limits, and D1 runs one statement at a time.
export const RESERVE = `INSERT INTO ${TABLE} (feature, reader, hour, day)
SELECT ?1, ?2, ?3, ?4
WHERE (SELECT COUNT(*) FROM ${TABLE} WHERE feature = ?1 AND reader = ?2 AND hour = ?3) < ?5
  AND (SELECT COUNT(*) FROM ${TABLE} WHERE feature = ?1 AND day = ?4) < ?6`;

function json(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}

async function sha256Hex(text) {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(d), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Check the conversation: the status to answer, or null when it is good. */
function checkBody(body) {
  if (!body || typeof body !== "object" || Array.isArray(body)) return 400;
  if (Object.keys(body).length !== 1 || !Array.isArray(body.messages)) return 400;
  const m = body.messages;
  if (m.length === 0) return 400;
  if (m.length > MAX_MESSAGES) return 413;
  for (const x of m) {
    if (!x || typeof x !== "object" || Object.keys(x).some((k) => k !== "role" && k !== "content")) return 400;
    if (x.role !== "user" && x.role !== "assistant") return 400;
    if (typeof x.content !== "string") return 400;
    if (x.content.length > MAX_MESSAGE_CHARS) return 413;
  }
  if (m[m.length - 1].role !== "user") return 400;
  return null;
}

/**
 * Make the route. `build` holds, per feature this copy uses:
 * {instructions, model, maxOutputTokens, hourlyPerReader, dailyPerFeature,
 *  tips: [{text}], tipChars}, and optionally `database`, the D1 binding's
 * name (default "DB"). `deps` lets tests pass `fetch` and `now`.
 */
export function makeAiRoute(build, deps = {}) {
  const doFetch = deps.fetch || ((...a) => fetch(...a));
  const now = deps.now || (() => Date.now());
  const features = build.features || {};
  const binding = build.database || "DB";
  let created = false;

  return async function route(request, env) {
    const url = new URL(request.url);
    const m = /^\/sitesync\/ai\/([a-z][a-z0-9_-]{0,63})$/.exec(url.pathname);
    // Only the ai features this copy uses exist; a link entry plus a key
    // never spends money.
    if (!m || !Object.hasOwn(features, m[1])) return json(404, { error: "not_found" });
    const f = features[m[1]];
    if (request.method !== "POST") return json(405, { error: "method_not_allowed" });
    const reader = request.headers.get("oai-authenticated-user-id");
    if (!reader) return json(401, { error: "sign_in_required" });
    if (request.headers.get("origin") !== url.origin) return json(403, { error: "forbidden" });
    const type = (request.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
    if (type !== "application/json") return json(403, { error: "forbidden" });
    if (!env.OPENAI_API_KEY) return json(503, { error: "not_configured" });

    const raw = await request.text();
    if (new TextEncoder().encode(raw).length > MAX_BODY_BYTES) return json(413, { error: "too_large" });
    let body;
    try {
      body = JSON.parse(raw);
    } catch {
      return json(400, { error: "bad_request" });
    }
    const bad = checkBody(body);
    if (bad === 413) return json(413, { error: "too_large" });
    if (bad) return json(400, { error: "bad_request" });

    const db = env[binding];
    if (!db) return json(503, { error: "not_configured" });
    if (!created) {
      await db.prepare(CREATE).run();
      created = true;
    }
    const t = now();
    const hour = Math.floor(t / 3_600_000);
    const day = Math.floor(t / 86_400_000);
    const who = await sha256Hex(`${m[1]}\n${reader}`);
    const r = await db
      .prepare(RESERVE)
      .bind(m[1], who, hour, day, f.hourlyPerReader, f.dailyPerFeature)
      .run();
    if (!r || !r.meta || r.meta.changes !== 1) return json(429, { error: "rate_limited" });

    let system = f.instructions;
    if (f.tips && f.tips.length) {
      system += `\n\n${untrustedBlock(f.tips, { max: f.tipChars || 280 }).text}`;
    }
    let res;
    try {
      res = await doFetch("https://api.openai.com/v1/chat/completions", {
        method: "POST",
        headers: {
          authorization: `Bearer ${env.OPENAI_API_KEY}`,
          "content-type": "application/json",
        },
        body: JSON.stringify({
          model: f.model,
          max_completion_tokens: f.maxOutputTokens,
          store: false,
          messages: [{ role: "system", content: system }, ...body.messages],
        }),
      });
    } catch {
      return json(502, { error: "failed" });
    }
    if (res.status === 429) return json(429, { error: "rate_limited" });
    if (!res.ok) return json(502, { error: "failed" });
    let out;
    try {
      out = await res.json();
    } catch {
      return json(502, { error: "failed" });
    }
    const choice = out && Array.isArray(out.choices) ? out.choices[0] : null;
    const text = choice && choice.message && typeof choice.message.content === "string" ? choice.message.content : null;
    if (text === null) return json(502, { error: "failed" });
    return json(200, { text, truncated: choice.finish_reason === "length" });
  };
}
