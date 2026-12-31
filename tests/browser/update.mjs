// The "new version available" notice in a real browser, on the chat demo's
// GitHub Pages copy:
//
//   node tests/browser/update.mjs
//
// It stamps two builds of site/chat from a git repository of its own, with
// made-up commits, and serves one folder below /sitesync/chat/, as a Pages
// project site is served. A page opened on the first build sees nothing
// while the first build is served. Once the second build is swapped in and
// the page gains focus, it shows the notice. A draft typed in the composer
// survives the reader's update; a draft the browser refuses to keep stops
// the reload, and the page says so.
//
// The focus is a `focus` event dispatched on the page's window: headless
// Chrome gives a background tab no real focus change to wait for.
//
// `mise run browser:update` builds the programs first. Nothing leaves this
// machine.
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize, sep } from "node:path";
import { Browser, fail, removeScratch, repo, scratch } from "./driver.mjs";
import { SAVE_FAILED_WORDS } from "../../site/shared/sitesync.js";

const PROGRAMS = join(process.env.CARGO_TARGET_DIR || join(repo, "target"), "programs");
const PREFIX = "/sitesync/chat/";
const DRAFT = "A half-written message about the 7:30 meeting";

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".jsonl": "application/octet-stream",
};

/** Serve `dir` on localhost below PREFIX, where `x` also finds `x.html`, as Pages does. */
function serve(dir) {
  const server = createServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, "http://localhost").pathname);
    const send = (status, type, body) => {
      res.writeHead(status, { "content-type": type, "cache-control": "no-cache" });
      res.end(body);
    };
    if (!path.startsWith(PREFIX)) return send(404, "text/plain", "not found");
    let rel = path.slice(PREFIX.length);
    if (rel === "" || rel.endsWith("/")) rel += "index.html";
    let file = normalize(join(dir, rel));
    if (!file.startsWith(dir + sep)) return send(404, "text/plain", "not found");
    if (!existsSync(file) && existsSync(`${file}.html`)) file = `${file}.html`;
    if (!existsSync(file) || !statSync(file).isFile()) return send(404, "text/plain", "not found");
    send(200, TYPES[extname(file)] || "application/octet-stream", readFileSync(file));
  });
  return new Promise((ok) =>
    server.listen(0, "127.0.0.1", () => ok({ url: `http://localhost:${server.address().port}${PREFIX}`, close: () => server.close() })),
  );
}

/** Put `build`'s files in the served folder in place of what it held. */
function swapIn(live, build) {
  for (const f of readdirSync(live)) rmSync(join(live, f), { recursive: true, force: true });
  cpSync(build, live, { recursive: true });
}

/**
 * Two stamped Pages builds of site/chat, from a repository of their own:
 * the second after a made-up commit that changes the demo's title.
 */
function twoBuilds(dir) {
  const src = join(dir, "repo");
  mkdirSync(join(src, "site"), { recursive: true });
  mkdirSync(join(src, ".mise/tasks/site"), { recursive: true });
  const skip = (p) => /\/(dist|records|\.sitesync)(\/|$)/.test(p);
  cpSync(join(repo, "site/chat"), join(src, "site/chat"), { recursive: true, filter: (p) => !skip(p) });
  cpSync(join(repo, "site/shared"), join(src, "site/shared"), { recursive: true });
  cpSync(join(repo, ".mise/tasks/site/build"), join(src, ".mise/tasks/site/build"));
  writeFileSync(join(src, ".gitignore"), "dist/\n.sitesync/\n");
  writeFileSync(join(dir, "gitconfig"), "");
  const env = {
    PATH: process.env.PATH,
    HOME: dir,
    GIT_CONFIG_GLOBAL: join(dir, "gitconfig"),
    GIT_CONFIG_NOSYSTEM: "1",
    XDG_CONFIG_HOME: join(dir, "config"),
  };
  const git = (...args) =>
    execFileSync("git", ["-c", "user.name=sitesync-test", "-c", "user.email=test@example.invalid", ...args], { cwd: src, env, stdio: ["ignore", "pipe", "pipe"] });
  const build = (name) => {
    execFileSync(join(src, ".mise/tasks/site/build"), ["--site", "site/chat", "--out", join(dir, name), "--stamp", join(PROGRAMS, "sitesync")], {
      cwd: src,
      env,
      stdio: ["ignore", "ignore", "inherit"],
    });
    return { dir: join(dir, name, "pages"), stamp: JSON.parse(readFileSync(join(dir, name, "pages/sitesync-build.json"), "utf8")) };
  };
  git("init", "--quiet", "--initial-branch=main");
  git("add", "-A");
  git("commit", "--quiet", "-m", "✨ feat(chat): the chat demo (#3)");
  const first = build("v1");
  const page = join(src, "site/chat/index.html");
  writeFileSync(page, readFileSync(page, "utf8").replace("<title>Chat - sitesync demo</title>", "<title>Chat, newer - sitesync demo</title>"));
  git("commit", "--quiet", "-am", "🐛 fix(chat): a newer title (#4)");
  const second = build("v2");
  if (first.stamp.source_commit === second.stamp.source_commit) fail("the two builds name the same commit");
  return [first, second];
}

/** Open the chat at `url` and wait for its build line; marks the page so a reload shows. */
async function openChat(profile, url) {
  const tab = await profile.tab(url, { ready: false });
  await tab.until(`!!document.querySelector(".sitesync-build") && !!document.getElementById("composer-text")`, "the chat to show its build line");
  await tab.eval(`window.sameDocument = true`);
  return tab;
}

/** Dispatch focus, as a reader coming back to the tab, and wait until the stamp has been fetched. */
async function focusAndCheck(tab) {
  const before = await tab.eval(`performance.getEntriesByType("resource").filter((e) => e.name.endsWith("/sitesync-build.json")).length`);
  await tab.eval(`window.dispatchEvent(new Event("focus"))`);
  await tab.until(
    `performance.getEntriesByType("resource").filter((e) => e.name.endsWith("/sitesync-build.json")).length > ${before}`,
    "the page to fetch its stamp",
  );
  // Let the answer reach the page.
  await new Promise((r) => setTimeout(r, 200));
}

async function typeDraft(tab) {
  await tab.eval(`document.getElementById("composer-text").focus()`);
  await tab.send("Input.insertText", { text: DRAFT });
  if ((await tab.eval(`document.getElementById("composer-text").value`)) !== DRAFT) fail("the draft did not reach the composer");
}

/** Wait until the tab shows a new document, tolerating the moment between the two. */
async function untilReloaded(tab) {
  const end = Date.now() + 15_000;
  while (Date.now() < end) {
    try {
      if (await tab.eval(`window.sameDocument !== true && !!document.querySelector(".sitesync-build")`)) return;
    } catch {
      // the old document is going away
    }
    await new Promise((r) => setTimeout(r, 50));
  }
  fail("the page did not reload after the reader chose to update");
}

async function main() {
  const dir = scratch("browser-update");
  let browser;
  let host;
  try {
    const [v1, v2] = twoBuilds(dir);
    const live = join(dir, "live");
    mkdirSync(live);
    swapIn(live, v1.dir);
    host = await serve(live);
    browser = await Browser.start(dir);
    console.log(`browser ${browser.product}`);
    const profile = await browser.profile();

    // 1. The served build is the page's own: no notice.
    const same = await openChat(profile, host.url);
    const waiting = await openChat(profile, host.url);
    await focusAndCheck(same);
    if (await same.eval(`!!document.querySelector(".sitesync-update")`)) fail("the page offered an update to its own build");
    console.log("ok  a page whose build is still served shows no notice");

    // 2. A newer build is swapped in: the notice names it, and nothing reloads.
    swapIn(live, v2.dir);
    await focusAndCheck(waiting);
    const text = await waiting.eval(`document.querySelector(".sitesync-update")?.textContent ?? ""`);
    if (!text.includes(`A new version of this page is available: ${v2.stamp.label}.`)) fail(`the notice says ${JSON.stringify(text)}`);
    await new Promise((r) => setTimeout(r, 500));
    if (!(await waiting.eval(`window.sameDocument === true`))) fail("the page reloaded by itself");
    console.log(`ok  a newer build shows the notice for ${v2.stamp.label}, and the page stays`);

    // 3. The reader types a draft and chooses to update: the draft survives.
    await typeDraft(waiting);
    await waiting.eval(`document.querySelector(".sitesync-update .sitesync-button").click()`);
    await untilReloaded(waiting);
    const after = await waiting.eval(`document.getElementById("composer-text").value`);
    if (after !== DRAFT) fail(`after the update the composer holds ${JSON.stringify(after)}`);
    const commit = await waiting.eval(`document.querySelector('meta[name="sitesync-commit"]').content`);
    if (commit !== v2.stamp.source_commit) fail(`after the update the page is on ${commit}`);
    if (await waiting.eval(`!!document.querySelector(".sitesync-update")`)) fail("the updated page still offers an update");
    console.log("ok  the reader's update reloads onto the newer build, and the draft is back in the composer");

    // 4. The browser refuses to keep the draft: the page stays and says so.
    swapIn(live, v1.dir);
    const refused = await openChat(profile, host.url);
    swapIn(live, v2.dir);
    await focusAndCheck(refused);
    await refused.eval(`Storage.prototype.setItem = function () { throw new DOMException("full", "QuotaExceededError"); }`);
    await typeDraft(refused);
    await refused.eval(`document.querySelector(".sitesync-update .sitesync-button").click()`);
    await refused.until(`document.querySelector(".sitesync-update-status")?.textContent === ${JSON.stringify(SAVE_FAILED_WORDS)}`, "the page to say the save failed");
    await new Promise((r) => setTimeout(r, 1000));
    if (!(await refused.eval(`window.sameDocument === true`))) fail("the page reloaded although the draft could not be kept");
    if ((await refused.eval(`document.getElementById("composer-text").value`)) !== DRAFT) fail("the draft left the composer");
    console.log("ok  a draft the browser refuses to keep stops the reload, and the page says so");
    console.log("browser:update: ok");
  } finally {
    if (host) host.close();
    if (browser) await browser.stop();
    removeScratch(dir);
  }
}

main().catch((e) => {
  console.error(`browser:update: ${e.message}`);
  process.exit(1);
});
