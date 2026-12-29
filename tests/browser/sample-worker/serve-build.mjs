// Runs the Worker of a built ChatGPT Sites project on this machine:
//
//   node tests/browser/sample-worker/serve-build.mjs --project DIR [--port N]
//
// DIR is what `site:build --copy chatgpt` writes for a site with server
// code: .openai/hosting.json and dist/server/index.js. The runner imports
// that module and sends every request to its `fetch`, as a Site would. It
// listens on 127.0.0.1 only and prints `{"listening":"http://127.0.0.1:<port>"}`
// before it serves, as serve.mjs does.
//
// It stands in for the parts of a ChatGPT Site the Worker does not do itself:
//
// - Sign-in. A test names its made-up account in `x-fake-author`; the
//   runner drops every `oai-` header the client sent and sets
//   `oai-authenticated-user-id` from that account, as serve.mjs does. On a
//   real host the identity comes from the host's own sign-in.
// - The environment. `env` holds the D1 stand-in in d1.mjs under the
//   binding hosting.json names, and nothing else: no secret, so no model
//   key, and the Worker's ai route can never call a model from here.
import { createServer } from "node:http";
import { readFileSync, realpathSync } from "node:fs";
import { join, resolve } from "node:path";
import { FakeD1 } from "./d1.mjs";

function usage(problem) {
  console.error(`serve-build.mjs: ${problem}\nusage: serve-build.mjs --project DIR [--port N]`);
  process.exit(2);
}

const opts = { port: 0, project: null };
const a = process.argv.slice(2);
for (let i = 0; i < a.length; i += 2) {
  const v = a[i + 1];
  if (v === undefined) usage(`${a[i]} needs a value`);
  if (a[i] === "--port") opts.port = Number(v);
  else if (a[i] === "--project") opts.project = realpathSync(resolve(v));
  else usage(`unknown argument ${a[i]}`);
}
if (!opts.project) usage("--project is required");

// The Worker may reach nothing beyond this runner: its every outgoing
// request fails here, so even a route that lost its key check calls no model.
globalThis.fetch = async (input) => {
  const url = typeof input === "string" ? input : input.url;
  console.error(`serve-build.mjs: refused the Worker's request to ${new URL(url).origin}`);
  throw new TypeError("serve-build.mjs allows the Worker no outgoing request");
};

const hosting = JSON.parse(readFileSync(join(opts.project, ".openai/hosting.json"), "utf8"));
if (hosting.static != null) usage(`${opts.project} is a static Sites project, with no Worker to run`);
const source = readFileSync(join(opts.project, "dist/server/index.js"), "utf8");
// A data URL loads the module as ESM, as the Sites plugin's own check does.
const worker = (await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`)).default;
if (typeof worker?.fetch !== "function") usage(`${opts.project}/dist/server/index.js does not default-export fetch`);

const env = {};
if (typeof hosting.d1 === "string") env[hosting.d1] = new FakeD1();

const ID = /^[A-Za-z0-9_-]{1,64}$/;
const MAX_BODY = 1 << 20;
const HOP = ["host", "connection", "content-length", "transfer-encoding", "keep-alive", "upgrade", "expect"];

function toRequest(req, body, origin) {
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) {
    const name = k.toLowerCase();
    if (name.startsWith("oai-") || name.startsWith("x-fake-author") || HOP.includes(name)) continue;
    headers.set(name, Array.isArray(v) ? v.join(", ") : v);
  }
  const account = req.headers["x-fake-author"];
  if (typeof account === "string" && ID.test(account)) headers.set("oai-authenticated-user-id", account);
  const init = { method: req.method, headers };
  if (body.length && req.method !== "GET" && req.method !== "HEAD") init.body = body;
  return new Request(`${origin}${req.url}`, init);
}

const server = createServer((req, res) => {
  const chunks = [];
  let size = 0;
  req.on("data", (c) => {
    size += c.length;
    if (size > MAX_BODY) {
      res.writeHead(413, { "content-type": "application/json", connection: "close" });
      res.end('{"error":"too_large"}\n');
      req.destroy();
    } else chunks.push(c);
  });
  req.on("end", async () => {
    if (size > MAX_BODY) return;
    const origin = `http://${req.headers.host || `127.0.0.1:${server.address().port}`}`;
    try {
      const answer = await worker.fetch(toRequest(req, Buffer.concat(chunks), origin), env, {});
      const bytes = Buffer.from(await answer.arrayBuffer());
      const headers = { connection: "close" };
      answer.headers.forEach((v, k) => {
        headers[k] = v;
      });
      res.writeHead(answer.status, headers);
      res.end(bytes);
    } catch (e) {
      console.error(`serve-build.mjs: ${e.stack || e}`);
      if (!res.headersSent) {
        res.writeHead(500, { "content-type": "application/json", connection: "close" });
        res.end('{"error":"worker_threw"}\n');
      }
    }
  });
});

server.listen(opts.port, "127.0.0.1", () => {
  console.log(JSON.stringify({ listening: `http://127.0.0.1:${server.address().port}` }));
});
