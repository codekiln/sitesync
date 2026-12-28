// The browser driver the offline-sync cases share: it starts
// sitesync-fake-sync-host and an installed Chrome, and gives each case the
// steps it needs.
//
// It drives Chrome through the Chrome DevTools Protocol over Node's own
// WebSocket, so it needs no JavaScript package. It finds Chrome at
// $SITESYNC_CHROME, the usual macOS path, or google-chrome, chromium or
// chromium-browser on PATH, and the fake host at $SITESYNC_FAKE_SYNC_HOST or
// target/debug/sitesync-fake-sync-host.
//
// Everything runs on this machine. Chrome gets a new profile in a throwaway
// folder under ~/.cache, which the caller removes, and its host resolver
// answers only localhost, so no request leaves the machine. Each case opens
// its tabs in a browser context of its own, which keeps its storage apart
// from every other case's, as a fresh profile would.
//
// The steps:
//
// - `Browser.profile()` makes a new browser context; `Profile.tab(url)`
//   opens a tab in it, so a second call is a second tab on the same profile.
// - `Tab.offline()` and `Tab.online()` switch that tab's network off and on.
// - `Tab.close()` closes the tab; `Profile.tab(url)` reopens the page.
// - `Tab.signIn(account)` signs the tab in as another made-up account.
// - `Host.control(switches)` sets the fake host's switches between steps.
import { spawn, execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { homedir, platform } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

export const here = dirname(fileURLToPath(import.meta.url));
export const repo = resolve(here, "../..");
const STEP_MS = 15_000;

export function fail(msg) {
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

/** Stop a program and wait until it has exited. */
function stop(child) {
  if (child.exitCode !== null || child.signalCode !== null) return null;
  return new Promise((ok) => {
    child.on("exit", ok);
    child.kill();
  });
}

/** A throwaway folder under ~/.cache/sitesync, never /tmp. */
export function scratch(name) {
  const cache = process.env.XDG_CACHE_HOME || join(homedir(), ".cache");
  mkdirSync(join(cache, "sitesync"), { recursive: true });
  return mkdtempSync(join(cache, "sitesync", `${name}-`));
}

export function removeScratch(dir) {
  rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
}

/** Copy the synthetic site and the browser module into `dir`. */
export function copySite(dir) {
  cpSync(join(here, "smoke-site"), dir, { recursive: true });
  mkdirSync(join(dir, "shared"));
  cpSync(join(repo, "site/shared/sitesync.js"), join(dir, "shared/sitesync.js"));
  return dir;
}

/** sitesync-fake-sync-host serving `siteDir`; `args` adds options such as `--rows`. */
export class Host {
  static async start(siteDir, args = []) {
    const bin = process.env.SITESYNC_FAKE_SYNC_HOST || join(repo, "target/debug/sitesync-fake-sync-host");
    if (!existsSync(bin)) fail(`no fake host at ${bin}: run cargo build -p sitesync --bin sitesync-fake-sync-host`);
    const h = startAndRead(bin, ["--site", siteDir, ...args], "stdout", /^\{"listening":"http:\/\/127\.0\.0\.1:(\d+)"\}$/);
    const port = (await h.line)[1];
    return new Host(h.child, port);
  }

  constructor(child, port) {
    this.child = child;
    this.origin = `http://localhost:${port}`;
    this.api = `http://127.0.0.1:${port}`;
  }

  async get(path) {
    const r = await fetch(`${this.api}${path}`);
    if (!r.ok) fail(`${path}: ${r.status}`);
    return r.json();
  }

  /** Every row of a collection, in the host's order, and the cursor after the last. */
  async all(collection) {
    const b = await this.get(`/api/changes?collection=${collection}&limit=1000`);
    return { rows: b.rows, cursor: b.cursor };
  }

  /** Set the fake host's switches, such as `{deliver_twice: 1}` or `{break: "ignore_base"}`. */
  async control(switches) {
    const r = await fetch(`${this.api}/api/control`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(switches),
    });
    if (!r.ok) fail(`control ${JSON.stringify(switches)}: ${r.status} ${await r.text()}`);
    return r.json();
  }

  stop() {
    return stop(this.child);
  }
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

/** A headless Chrome with a throwaway profile folder in `dir`. */
export class Browser {
  static async start(dir) {
    const args = [
      "--headless=new",
      "--remote-debugging-port=0",
      `--user-data-dir=${join(dir, "profile")}`,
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
    if (platform() === "linux" && process.env.CI) args.unshift("--no-sandbox");
    const c = startAndRead(findChrome(), args, "stderr", /^DevTools listening on (ws:\/\/\S+)$/);
    const browser = new Browser(c.child);
    browser.cdp = await Cdp.open((await c.line)[1]);
    browser.product = (await browser.cdp.send("Browser.getVersion")).product;
    return browser;
  }

  constructor(child) {
    this.child = child;
  }

  /** The profile Chrome started with. */
  defaultProfile() {
    return new Profile(this.cdp, undefined);
  }

  /** A new browser context: storage of its own, as a fresh profile has. */
  async profile() {
    const { browserContextId } = await this.cdp.send("Target.createBrowserContext", { disposeOnDetach: true });
    return new Profile(this.cdp, browserContextId);
  }

  async stop() {
    await this.cdp.send("Browser.close").catch(() => {});
    await stop(this.child);
  }
}

export class Profile {
  constructor(cdp, contextId) {
    this.cdp = cdp;
    this.contextId = contextId;
  }

  /** Open `url` in a new tab of this profile and wait for the page to be ready. */
  async tab(url) {
    const params = { url: "about:blank" };
    if (this.contextId) params.browserContextId = this.contextId;
    const { targetId } = await this.cdp.send("Target.createTarget", params);
    const { sessionId } = await this.cdp.send("Target.attachToTarget", { targetId, flatten: true });
    const tab = new Tab(this.cdp, targetId, sessionId);
    await tab.send("Runtime.enable");
    await tab.send("Page.enable");
    await tab.send("Network.enable");
    await tab.send("Page.navigate", { url });
    await tab.ready();
    return tab;
  }

  async close() {
    if (this.contextId) await this.cdp.send("Target.disposeBrowserContext", { browserContextId: this.contextId });
  }
}

/** One tab: evaluate script in it, wait for conditions, and take the steps. */
export class Tab {
  constructor(cdp, targetId, sessionId) {
    this.cdp = cdp;
    this.target = targetId;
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
      await new Promise((r) => setTimeout(r, 25));
    }
    fail(`timed out waiting for ${what}`);
  }

  state() {
    return this.eval(`document.body && document.body.dataset.state`);
  }

  ready() {
    return this.until(`document.body && document.body.dataset.state === "ready"`, "the page to be ready");
  }

  async reload() {
    await this.send("Page.reload");
    await this.ready();
  }

  /** Write a message through the page's form and wait until the host answered. */
  async post(text) {
    await this.eval(`document.getElementById("text").focus()`);
    await this.send("Input.insertText", { text });
    await this.eval(`document.querySelector("#post button").click()`);
    await this.until(`document.body.dataset.state === "sent"`, "the message to be sent");
  }

  /** Choose a notify setting for the chosen channel. */
  async setNotify(value) {
    await this.eval(
      `(() => { const s = document.getElementById("notify"); s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event("change")); })()`,
    );
  }

  /** Sign this tab in as another made-up account. */
  async signIn(account) {
    await this.eval(`document.getElementById("account").value = ${JSON.stringify(account)}`);
    await this.eval(`document.querySelector("#signin button").click()`);
    await this.until(`document.body.dataset.state === "signed-in"`, `the tab to sign in as ${account}`);
    const who = await this.eval(`document.getElementById("who").textContent`);
    if (who !== account) fail(`the tab is signed in as ${who}, not ${account}`);
  }

  async network(offline) {
    await this.send("Network.emulateNetworkConditions", {
      offline,
      latency: 0,
      downloadThroughput: -1,
      uploadThroughput: -1,
    });
  }

  /** Switch the tab's network off; the page sees navigator.onLine turn false. */
  async offline() {
    await this.network(true);
    await this.until(`navigator.onLine === false`, "the tab to be offline");
  }

  /** Switch the tab's network back on. */
  async online() {
    await this.network(false);
    await this.until(`navigator.onLine === true`, "the tab to be online");
  }

  /** Close the tab, as a reader closing it would. */
  async close() {
    await this.cdp.send("Target.closeTarget", { targetId: this.target });
  }
}
