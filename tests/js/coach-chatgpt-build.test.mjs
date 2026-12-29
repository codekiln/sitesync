// The coach's ChatGPT build, as `site:build --copy chatgpt` writes it, run
// on this machine by tests/browser/sample-worker/serve-build.mjs with the
// D1 stand-in and no key. It shows the build carries the reference route,
// site/coach/worker/ai.js, and that the route answers as the
// browser-abilities spec says: 404 for the coach while the chatgpt entry
// links to the claude copy, and 503 on a copy that uses the coach but whose
// Site holds no OPENAI_API_KEY. Each break below must turn the check red.
// It opens no connection beyond 127.0.0.1 and calls no model. Every id and
// account is made up.

import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../..", import.meta.url));
const BUILD = join(ROOT, ".mise/tasks/site/build");
const SERVE = join(ROOT, "tests/browser/sample-worker/serve-build.mjs");
const PROJECT_ID = "appgprj_fake0000example";
const READER = "reader-fake-1";
const KEY_CHECK = 'if (!env.OPENAI_API_KEY) return json(503, { error: "not_configured" });';
const DISPATCH = 'if (url.pathname.startsWith("/sitesync/ai/")) return ai(request, env);';

const cache = process.env.XDG_CACHE_HOME || join(homedir(), ".cache");
mkdirSync(cache, { recursive: true });

function scratch(t) {
  const dir = mkdtempSync(join(cache, "sitesync-coach-chatgpt."));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

/** Build `site` for the chatgpt copy into `<out>/chatgpt/`. */
function build(site, out) {
  execFileSync(BUILD, ["--site", site, "--copy", "chatgpt", "--project-id", PROJECT_ID, "--out", out], {
    cwd: ROOT,
    stdio: ["ignore", "ignore", "pipe"],
  });
  return join(out, "chatgpt");
}

/** A copy of the coach whose chatgpt copy uses the coach, with made-up model settings. */
function coachThatUsesAi(dir, { route = true } = {}) {
  const site = join(dir, "coach");
  cpSync(join(ROOT, "site/coach"), site, { recursive: true, filter: (p) => !/\/(dist|\.sitesync)$/.test(p) });
  const m = JSON.parse(readFileSync(join(site, "sitesync.json"), "utf8"));
  m.features.coach.on.chatgpt = "use";
  writeFileSync(join(site, "sitesync.json"), `${JSON.stringify(m, null, 2)}\n`);
  writeFileSync(
    join(site, "worker/ai.json"),
    JSON.stringify({
      coach: {
        model: "gpt-fake-model",
        maxOutputTokens: 400,
        hourlyPerReader: 2,
        dailyPerFeature: 3,
        tips: { collection: "tips", field: "text", newest: 3, max: 280 },
      },
    }),
  );
  if (!route) rmSync(join(site, "worker/ai.js"));
  return site;
}

/** Run a project's Worker on 127.0.0.1 for the length of `fn`. */
async function serve(project, fn) {
  const child = spawn(process.execPath, [SERVE, "--project", project], { stdio: ["ignore", "pipe", "pipe"] });
  let err = "";
  child.stderr.on("data", (c) => (err += c));
  try {
    const origin = await new Promise((ok, no) => {
      createInterface({ input: child.stdout }).on("line", (l) => {
        const m = /"(http:\/\/127\.0\.0\.1:\d+)"/.exec(l);
        if (m) ok(m[1]);
      });
      child.on("exit", (code) => no(new Error(`serve-build.mjs exited ${code}: ${err.trim()}`)));
    });
    return await fn(origin);
  } finally {
    child.kill();
  }
}

function ask(origin, { reader = READER } = {}) {
  const headers = { "content-type": "application/json", origin };
  if (reader) headers["x-fake-author"] = reader;
  return fetch(`${origin}/sitesync/ai/coach`, {
    method: "POST",
    headers,
    body: JSON.stringify({ messages: [{ role: "user", content: "Would you take $350?" }] }),
  });
}

/**
 * What is wrong with a built project's route, for a copy that uses the
 * coach: an empty list when its Worker serves the page and answers a
 * signed-in, same-origin POST to /sitesync/ai/coach with 503 not_configured.
 */
async function problems(project) {
  const hosting = JSON.parse(readFileSync(join(project, ".openai/hosting.json"), "utf8"));
  if (hosting.static != null) return ["the build is a static Sites project, so it has no Worker and no route"];
  return serve(project, async (origin) => {
    const out = [];
    const page = await fetch(`${origin}/`);
    const html = await page.text();
    if (page.status !== 200 || !html.includes('<meta name="sitesync-host" content="chatgpt">')) {
      out.push(`GET / answered ${page.status} without the chatgpt host tag`);
    }
    const r = await ask(origin);
    const body = await r.text();
    if (r.status !== 503 || JSON.parse(body || "{}").error !== "not_configured") {
      out.push(`POST /sitesync/ai/coach answered ${r.status} ${body.trim()}, not 503 not_configured`);
    }
    return out;
  });
}

test("the coach's ChatGPT build is a Worker that serves its pages and answers 404 for the coach, which links to the claude copy", async (t) => {
  const project = build(join(ROOT, "site/coach"), scratch(t));
  assert.deepEqual(JSON.parse(readFileSync(join(project, ".openai/hosting.json"), "utf8")), {
    project_id: PROJECT_ID,
    d1: "DB",
    r2: null,
  });
  const worker = readFileSync(join(project, "dist/server/index.js"), "utf8");
  assert.match(worker, /^const BUILD = \{"features":\{\}\};$/m, "a link entry puts no feature in the route's build");
  await serve(project, async (origin) => {
    const page = await fetch(`${origin}/`);
    assert.equal(page.status, 200);
    assert.match(await page.text(), /<meta name="sitesync-host" content="chatgpt">/);
    const manifest = await fetch(`${origin}/sitesync.json`);
    assert.equal(manifest.status, 200);
    assert.equal((await manifest.json()).site, "coach");
    const r = await ask(origin);
    assert.equal(r.status, 404);
    assert.deepEqual(await r.json(), { error: "not_found" });
  });
});

test("a copy that uses the coach answers 503 without a key, and 401 without sign-in", async (t) => {
  const dir = scratch(t);
  const project = build(coachThatUsesAi(dir), join(dir, "out"));
  assert.deepEqual(await problems(project), []);
  await serve(project, async (origin) => {
    const r = await ask(origin, { reader: null });
    assert.equal(r.status, 401);
  });
  const worker = readFileSync(join(project, "dist/server/index.js"), "utf8");
  const built = JSON.parse(/^const BUILD = (.*);$/m.exec(worker)[1]);
  assert.deepEqual(Object.keys(built.features), ["coach"]);
  const coach = built.features.coach;
  assert.equal(coach.instructions, readFileSync(join(ROOT, "site/coach/ai/coach.md"), "utf8"));
  assert.equal(coach.model, "gpt-fake-model");
  assert.equal(coach.tips.length, 3, "the three newest tips in git go into the route's build");
  assert.ok(!/sk-[A-Za-z0-9]/.test(worker), "the build holds no key");
});

test("a build that leaves the route out turns the check red", async (t) => {
  const dir = scratch(t);
  const project = build(coachThatUsesAi(dir, { route: false }), join(dir, "out"));
  const found = await problems(project);
  assert.equal(found.length, 1, found.join("\n"));
  assert.match(found[0], /no Worker and no route/);
});

test("a Worker that does not send /sitesync/ai/ to the route turns the check red", async (t) => {
  const dir = scratch(t);
  const project = build(coachThatUsesAi(dir), join(dir, "out"));
  const path = join(project, "dist/server/index.js");
  const src = readFileSync(path, "utf8");
  assert.equal(src.split(DISPATCH).length, 2, "the Worker sends /sitesync/ai/ to the route in one place");
  writeFileSync(path, src.replace(DISPATCH, ""));
  const found = await problems(project);
  assert.equal(found.length, 1, found.join("\n"));
  assert.match(found[0], /answered 405/);
});

test("a route that loses its key check turns the check red and reaches no model", async (t) => {
  const dir = scratch(t);
  const project = build(coachThatUsesAi(dir), join(dir, "out"));
  const path = join(project, "dist/server/index.js");
  const src = readFileSync(path, "utf8");
  assert.equal(src.split(KEY_CHECK).length, 2, "the route checks for the key in one place");
  writeFileSync(path, src.replace(KEY_CHECK, ""));
  const found = await problems(project);
  assert.equal(found.length, 1, found.join("\n"));
  // serve-build.mjs refuses the Worker's request to the model, so the route answers 502.
  assert.match(found[0], /answered 502/);
});

test("a copy that uses an ai feature without model settings does not build", async (t) => {
  const dir = scratch(t);
  const site = coachThatUsesAi(dir);
  rmSync(join(site, "worker/ai.json"));
  assert.throws(() => build(site, join(dir, "out")), (e) => /worker\/ai\.json/.test(String(e.stderr)));
});
