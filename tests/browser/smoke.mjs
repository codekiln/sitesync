// The browser smoke test: a synthetic page in headless Chrome against
// sitesync-fake-sync-host on localhost.
//
//   node tests/browser/smoke.mjs
//
// It drives Chrome through the Chrome DevTools Protocol over Node's own
// WebSocket, so it needs no JavaScript package. It finds Chrome at
// $SITESYNC_CHROME, the usual macOS path, or google-chrome, chromium or
// chromium-browser on PATH, and the fake host at $SITESYNC_FAKE_SYNC_HOST or
// target/debug/sitesync-fake-sync-host. `mise run browser:smoke` builds the
// host first.
//
// Everything runs on this machine. Chrome gets a new profile in a throwaway
// folder under ~/.cache, which is removed afterwards, and its host resolver
// answers only localhost, so no request leaves the machine. The page and its
// rows are made up.
import { spawn, execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { homedir, platform } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "../..");
const STEP_MS = 15_000;

function fail(msg) {
  throw new Error(msg);
}

function findChrome() {
  if (process.env.SITESYNC_CHROME) return process.env.SITESYNC_CHROME;
  const mac = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
  if (platform() === "darwin" && existsSync(mac)) return mac;
  for (const name of ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"]) {
    try {
      return execFileSync("sh", ["-c", `command -v ${name}`], { encoding: "utf8" }).trim();
    } catch {
      // not on PATH; try the next name
    }
  }
  fail("no Chrome found: set SITESYNC_CHROME to a Chrome or Chromium binary");
}

/** Start a program and resolve with the first line of its stream that matches `re`. */
function startAndRead(cmd, args, stream, re) {
  const child = spawn(cmd, args, { stdio: ["ignore", "pipe", "pipe"] });
  const line = new Promise((ok, no) => {
    const t = setTimeout(() => no(new Error(`${cmd} printed no line matching ${re}`)), STEP_MS);
    createInterface({ input: child[stream] }).on("line", (l) => {
      const m = l.match(re);
      if (m) {
        clearTimeout(t);
        ok(m);
      }
    });
    child.on("exit", (code) => no(new Error(`${cmd} exited with ${code} before it was ready`)));
  });
  if (stream === "stdout") child.stderr.pipe(process.stderr);
  return { child, line };
}

/** A minimal Chrome DevTools Protocol client over one WebSocket. */
class Cdp {
  static open(url) {
    return new Promise((ok, no) => {
      const ws = new WebSocket(url);
      ws.onopen = () => ok(new Cdp(ws));
      ws.onerror = () => no(new Error(`could not open ${url}`));
    });
  }

  constructor(ws) {
    this.ws = ws;
    this.next = 1;
    this.waiting = new Map();
    this.handlers = [];
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      if (m.id && this.waiting.has(m.id)) {
        const { ok, no } = this.waiting.get(m.id);
        this.waiting.delete(m.id);
        m.error ? no(new Error(`${m.error.message}`)) : ok(m.result);
      } else if (m.method) {
        for (const h of this.handlers) h(m);
      }
    };
  }

  send(method, params = {}, sessionId) {
    const id = this.next++;
    this.ws.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise((ok, no) => this.waiting.set(id, { ok, no }));
  }

  on(h) {
    this.handlers.push(h);
  }
}

/** One page target: evaluate script in it and wait for conditions. */
class Page {
  constructor(cdp, sessionId) {
    this.cdp = cdp;
    this.session = sessionId;
    this.errors = [];
    cdp.on((m) => {
      if (m.sessionId !== sessionId) return;
      if (m.method === "Runtime.exceptionThrown") this.errors.push(m.params.exceptionDetails);
      if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") this.errors.push(m.params.args);
    });
  }

  send(method, params) {
    return this.cdp.send(method, params, this.session);
  }

  async eval(expression) {
    const r = await this.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) fail(`page script failed: ${r.exceptionDetails.text} ${expression}`);
    return r.result.value;
  }

  async until(expression, what) {
    const end = Date.now() + STEP_MS;
    while (Date.now() < end) {
      if (this.errors.length) fail(`the page reported an error: ${JSON.stringify(this.errors)}`);
      if (await this.eval(expression)) return;
      await new Promise((r) => setTimeout(r, 50));
    }
    fail(`timed out waiting for ${what}`);
  }
}

async function getJson(url) {
  const r = await fetch(url);
  if (!r.ok) fail(`${url}: ${r.status}`);
  return r.json();
}

async function main() {
  const cache = process.env.XDG_CACHE_HOME || join(homedir(), ".cache");
  mkdirSync(join(cache, "sitesync"), { recursive: true });
  const scratch = mkdtempSync(join(cache, "sitesync", "browser-smoke-"));
  const kids = [];
  try {
    // The page's folder: the synthetic site and a copy of the browser module.
    const siteDir = join(scratch, "site");
    cpSync(join(here, "smoke-site"), siteDir, { recursive: true });
    mkdirSync(join(siteDir, "shared"));
    cpSync(join(repo, "site/shared/sitesync.js"), join(siteDir, "shared/sitesync.js"));

    const hostBin = process.env.SITESYNC_FAKE_SYNC_HOST || join(repo, "target/debug/sitesync-fake-sync-host");
    if (!existsSync(hostBin)) fail(`no fake host at ${hostBin}: run cargo build -p sitesync --bin sitesync-fake-sync-host`);
    const host = startAndRead(hostBin, ["--site", siteDir], "stdout", /^\{"listening":"http:\/\/127\.0\.0\.1:(\d+)"\}$/);
    kids.push(host.child);
    const port = (await host.line)[1];
    const origin = `http://localhost:${port}`;
    const api = `http://127.0.0.1:${port}`;

    const chromeArgs = [
      "--headless=new",
      "--remote-debugging-port=0",
      `--user-data-dir=${join(scratch, "profile")}`,
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-background-networking",
      "--disable-component-update",
      "--disable-default-apps",
      "--disable-extensions",
      "--disable-sync",
      "--no-pings",
      // Keep Chrome away from the system keychain or password store.
      "--use-mock-keychain",
      "--password-store=basic",
      // Resolve no host name except this machine's.
      "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1",
      "about:blank",
    ];
    // Hosted Linux runners refuse Chrome's sandbox; the page is our own synthetic one.
    if (platform() === "linux" && process.env.CI) chromeArgs.unshift("--no-sandbox");
    const chrome = startAndRead(findChrome(), chromeArgs, "stderr", /^DevTools listening on (ws:\/\/\S+)$/);
    kids.push(chrome.child);
    const cdp = await Cdp.open((await chrome.line)[1]);
    console.log(`browser ${(await cdp.send("Browser.getVersion")).product}`);

    const { targetId } = await cdp.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await cdp.send("Target.attachToTarget", { targetId, flatten: true });
    const page = new Page(cdp, sessionId);
    await page.send("Runtime.enable");
    await page.send("Page.enable");

    // 1. The page opens against the fake host and reads git's made-up rows.
    await page.send("Page.navigate", { url: `${origin}/` });
    await page.until(`document.body && document.body.dataset.state === "ready"`, "the page to be ready");
    const channels = await page.eval(`[...document.querySelectorAll("#channels li")].map((l) => l.dataset.id)`);
    if (JSON.stringify(channels) !== JSON.stringify(["git:lobby", "git:sandbox"])) fail(`channels from git: ${channels}`);
    const gitMessages = await page.eval(`document.querySelectorAll('#messages li[data-from="git"]').length`);
    if (gitMessages !== 1) fail(`messages from git: ${gitMessages}`);
    console.log("ok  the page opened on localhost and read 2 channels and 1 message from git");

    // 2. A reader writes a made-up message.
    const text = "A made-up message from the browser smoke test.";
    await page.eval(`document.getElementById("text").focus()`);
    await page.send("Input.insertText", { text });
    await page.eval(`document.querySelector("#post button").click()`);
    await page.until(`document.body.dataset.state === "sent"`, "the message to be sent");
    await page.until(`document.querySelectorAll('#messages li[data-from="host"]').length === 1`, "the message to show");

    // 3. The reader changes a channel setting, a state row.
    await page.eval(`(() => { const s = document.getElementById("notify"); s.value = "mentions"; s.dispatchEvent(new Event("change")); })()`);
    await page.until(`document.body.dataset.state === "saved"`, "the setting to be saved");

    // The host holds each row once, with the writer from the header.
    const msgs = (await getJson(`${api}/api/changes?collection=messages`)).rows;
    if (msgs.length !== 1 || msgs[0].fields.text !== text || msgs[0].fields.channel !== "git:lobby" || msgs[0].author.id !== "reader-fake-1") {
      fail(`the host's messages: ${JSON.stringify(msgs)}`);
    }
    const sets = (await getJson(`${api}/api/changes?collection=settings`)).rows;
    if (sets.length !== 1 || sets[0].fields.notify !== "mentions" || sets[0].version !== 1) fail(`the host's settings: ${JSON.stringify(sets)}`);
    console.log("ok  the page wrote one message and one channel setting, and the host holds each once");

    // 4. After a reload the page reads both rows back from the host.
    await page.send("Page.reload");
    await page.until(`document.body && document.body.dataset.state === "ready"`, "the page to be ready again");
    const shown = await page.eval(`document.querySelector('#messages li[data-from="host"]')?.textContent`);
    if (shown !== `git:lobby ${text}`) fail(`the message after reload: ${shown}`);
    const notify = await page.eval(`document.getElementById("notify").value`);
    if (notify !== "mentions") fail(`the setting after reload: ${notify}`);
    console.log("ok  after a reload the page read the message and the setting back from the host");

    await cdp.send("Browser.close").catch(() => {});
    console.log("browser smoke: ok");
  } finally {
    // Wait for each program to exit, so Chrome has stopped writing its profile.
    await Promise.all(
      kids.map((k) => (k.exitCode !== null || k.signalCode !== null ? null : new Promise((ok) => { k.on("exit", ok); k.kill(); }))),
    );
    rmSync(scratch, { recursive: true, force: true, maxRetries: 5 });
  }
}

main().catch((e) => {
  console.error(`browser smoke: ${e.message}`);
  process.exit(1);
});
