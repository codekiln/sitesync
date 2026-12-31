// The playable piece on every copy: builds site/piece for each copy its
// manifest lists, checks each build against its adapter's describe answer
// and against the committed files, serves each build the way its host
// serves it, and plays the piece to its end in headless Chrome.
//
//   node tests/browser/piece.mjs
//
// `mise run browser:piece` builds the programs first. Nothing leaves this
// machine: the adapters answer only describe, and each host is a small
// server on localhost that follows what docs/static-sites.md records:
//
// - pages: the build below /sitesync/piece/, a project site's prefix, and
//   `x` finds `x.html`;
// - chatgpt: the static Site's dist/ folder at the root, and `x` finds
//   `x.html`;
// - claude: the build only at each file's own path below /_f/<version>/,
//   with index.html inside the artifact host's page skeleton, the newest in
//   WRAPPERS in crates/sitesync-claude/src/host.rs, read from that file.
//
// It then builds a copy without lock.js and checks that the same steps
// report that file, so the check cannot pass by accident.
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize, sep } from "node:path";
import { Browser, fail, removeScratch, repo, scratch } from "./driver.mjs";

const SITE = "site/piece";
// Every file the piece loads besides its page, as the build must hold it.
const FILES = ["piece.js", "lock.js", "sound.js", "piece.css", "assets/boat.png", "assets/chime.wav", "assets/knock.wav"];
const PROGRAMS = join(process.env.CARGO_TARGET_DIR || join(repo, "target"), "programs");

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".png": "image/png",
  ".wav": "audio/wav",
};

/** The artifact host's newest page skeleton, from the Claude adapter's source. */
function claudeSkeleton() {
  const src = readFileSync(join(repo, "crates/sitesync-claude/src/host.rs"), "utf8");
  const after = src.slice(src.indexOf("pub const WRAPPERS"));
  const head = after.match(/head: "((?:[^"\\]|\\.)*)",/);
  const tail = src.match(/const TAIL: &str = "((?:[^"\\]|\\.)*)";/);
  if (!head || !tail) fail("crates/sitesync-claude/src/host.rs holds no WRAPPERS head or TAIL this test can read");
  const unescape = (s) => s.replace(/\\(.)/g, (_, c) => ({ n: "\n", '"': '"', "\\": "\\" })[c] ?? fail(`an escape \\${c} in host.rs`));
  return { head: unescape(head[1]), tail: unescape(tail[1]) };
}

/**
 * Serve `dir` on localhost below `prefix`. With `exact`, a file is served
 * only at its own path (and a folder ending in / gives its index.html);
 * otherwise `x` also finds `x.html`. `wrap` puts index.html inside a
 * skeleton.
 */
function serve(dir, { prefix, exact, wrap }) {
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://localhost").pathname);
    const send = (status, type, body) => {
      res.writeHead(status, { "content-type": type });
      res.end(body);
    };
    if (!path.startsWith(prefix)) return send(404, "text/plain", "not found");
    let rel = path.slice(prefix.length);
    if (rel === "" || rel.endsWith("/")) rel += "index.html";
    let file = normalize(join(dir, rel));
    if (!file.startsWith(dir + sep)) return send(404, "text/plain", "not found");
    if (!exact && !existsSync(file) && existsSync(`${file}.html`)) file = `${file}.html`;
    if (!existsSync(file) || !statSync(file).isFile()) return send(404, "text/plain", "not found");
    let body = readFileSync(file);
    if (wrap && rel === "index.html") body = Buffer.concat([Buffer.from(wrap.head), body, Buffer.from(wrap.tail)]);
    send(200, TYPES[extname(file)] || "application/octet-stream", body);
  });
  return new Promise((ok) =>
    server.listen(0, "127.0.0.1", () => ok({ url: `http://localhost:${server.address().port}${prefix}`, close: () => server.close() })),
  );
}

function build(copy, extra = []) {
  execFileSync(join(repo, ".mise/tasks/site/build"), ["--site", SITE, "--copy", copy, ...extra], { cwd: repo, stdio: ["ignore", "ignore", "inherit"] });
}

/** Run `sitesync check --adapters` with the three host adapters; returns its output and status. */
function checkAdapters(dir) {
  const bin = join(dir, "adapters");
  mkdirSync(bin, { recursive: true, mode: 0o700 });
  const adapters = {};
  for (const copy of ["pages", "claude", "chatgpt"]) {
    const program = join(bin, `sitesync-${copy}`);
    copyFileSync(join(PROGRAMS, `sitesync-${copy}`), program);
    adapters[copy] = { program, env: {} };
  }
  const file = join(bin, "adapters.json");
  writeFileSync(file, JSON.stringify({ v: 1, adapters }));
  const r = spawnSync(join(PROGRAMS, "sitesync"), ["check", SITE, "--adapters", file], { cwd: repo, encoding: "utf8" });
  return { status: r.status, out: `${r.stdout}${r.stderr}` };
}

/** Open the piece at `url`, play it to the end, and return every problem found. */
async function play(browser, url) {
  const problems = [];
  const responses = [];
  const profile = await browser.profile();
  browser.cdp.on((m) => {
    if (m.method === "Network.responseReceived") responses.push({ session: m.sessionId, url: m.params.response.url, status: m.params.response.status });
    if (m.method === "Network.loadingFailed") responses.push({ session: m.sessionId, url: m.params.request?.url ?? m.params.requestId, status: m.params.errorText });
  });
  const tab = await profile.tab(url, { ready: false });
  // Only the build's own files: the browser also asks the origin for
  // /favicon.ico, which on the Claude copy is the host's, not the build's.
  const mine = () => responses.filter((r) => r.session === tab.session && r.url.startsWith(url));
  try {
    await tab.until(`document.body.dataset.piece !== "loading"`, "the piece to load", 5000);
  } catch {
    // reported below from the requests and the page's state
  }
  const state = await tab.eval(`document.body.dataset.piece`);
  for (const r of mine()) if (r.status !== 200) problems.push(`${new URL(r.url).pathname} answered ${r.status}`);
  const asked = new Set(mine().map((r) => new URL(r.url).pathname.slice(new URL(url).pathname.length)));
  for (const f of FILES) if (!asked.has(f)) problems.push(`the page never loaded ${f}`);
  if (state !== "ready") {
    problems.push(`the piece is ${state}`);
    await profile.close();
    return problems;
  }
  if ((await tab.eval(`document.getElementById("boat").naturalWidth`)) !== 32) problems.push("assets/boat.png did not decode to 32 pixels wide");

  // A refused move first, then the fewest moves, the last one by key.
  for (const m of ["upper", "lower", "row", "lower", "fill", "fill", "fill", "fill", "upper"]) {
    await tab.eval(`document.querySelector('[data-move="${m}"]').click()`);
  }
  for (const type of ["keyDown", "keyUp"]) await tab.send("Input.dispatchKeyEvent", { type, key: "r", code: "KeyR", text: type === "keyDown" ? "r" : undefined });
  await tab.until(`document.body.dataset.done === "yes"`, "the boat to pass the lock").catch((e) => problems.push(e.message));
  const sounds = await tab.eval(`document.body.dataset.sounds`);
  if (sounds !== "knock,chime,chime,chime") problems.push(`the piece asked for the sounds ${sounds}`);
  const moves = await tab.eval(`document.getElementById("moves").textContent`);
  if (moves !== "9") problems.push(`the piece counted ${moves} moves`);
  await profile.close();
  return problems;
}

async function main() {
  const dir = scratch("browser-piece");
  let browser;
  const servers = [];
  try {
    // 1. Build each copy into site/piece/dist/, where check --adapters looks.
    rmSync(join(repo, SITE, "dist"), { recursive: true, force: true });
    build("pages");
    build("claude");
    build("chatgpt", ["--project-id", "appgprj_fake0000example"]);
    const builds = {
      pages: join(repo, SITE, "dist/pages"),
      claude: join(repo, SITE, "dist/claude"),
      chatgpt: join(repo, SITE, "dist/chatgpt/dist"),
    };

    // 2. Each build holds the piece's files as committed.
    for (const [copy, out] of Object.entries(builds)) {
      for (const f of FILES) {
        const built = join(out, f);
        if (!existsSync(built)) fail(`the ${copy} build lacks ${f}`);
        if (!readFileSync(built).equals(readFileSync(join(repo, SITE, f)))) fail(`the ${copy} build's ${f} differs from ${SITE}/${f}`);
      }
    }
    console.log(`ok  each of the 3 builds holds the piece's ${FILES.length} files as committed`);

    // 3. Each build fits what its adapter's describe reports.
    const fit = checkAdapters(dir);
    if (fit.status !== 0) fail(`sitesync check --adapters found problems:\n${fit.out}`);
    console.log("ok  sitesync check --adapters finds no problem in any copy");
    // A file the artifact host does not serve fails that check, naming it.
    const odd = join(builds.claude, "captions.vtt");
    writeFileSync(odd, "WEBVTT\n");
    const bad = checkAdapters(join(dir, "odd"));
    rmSync(odd);
    if (bad.status === 0 || !/claude: files of a type its host does not serve: captions\.vtt/.test(bad.out)) fail(`check --adapters let a .vtt file through:\n${bad.out}`);
    console.log("ok  a .vtt file in the claude build fails check --adapters, by name");

    // 4. Serve each build as its host does, and play the piece from it.
    const hosts = {
      pages: await serve(builds.pages, { prefix: "/sitesync/piece/", exact: false }),
      chatgpt: await serve(builds.chatgpt, { prefix: "/", exact: false }),
      claude: await serve(builds.claude, { prefix: "/_f/1700000000-fake/", exact: true, wrap: claudeSkeleton() }),
    };
    servers.push(...Object.values(hosts));
    browser = await Browser.start(dir);
    console.log(`browser ${browser.product}`);
    for (const [copy, host] of Object.entries(hosts)) {
      const problems = await play(browser, host.url);
      if (problems.length) fail(`the ${copy} copy at ${host.url}: ${problems.join("; ")}`);
      console.log(`ok  the ${copy} copy loaded every file, decoded the image and both sounds, and the boat passed the lock`);
    }

    // 5. A build without lock.js is caught, by name.
    const broken = join(dir, "broken");
    cpSync(builds.pages, broken, { recursive: true });
    rmSync(join(broken, "lock.js"));
    const host = await serve(broken, { prefix: "/sitesync/piece/", exact: false });
    servers.push(host);
    const problems = await play(browser, host.url);
    if (!problems.some((p) => p.includes("lock.js answered 404"))) fail(`a build without lock.js gave: ${problems.join("; ") || "no problem"}`);
    console.log("ok  a build without lock.js is reported: lock.js answered 404");
    console.log("browser:piece: ok");
  } finally {
    for (const s of servers) s.close();
    if (browser) await browser.stop();
    removeScratch(dir);
  }
}

main().catch((e) => {
  console.error(`browser:piece: ${e.message}`);
  process.exit(1);
});
