// The "new version available" notice: on the GitHub Pages copy, a page that
// becomes visible or gains focus fetches its build's stamp and offers the
// reader an update when the stamp names another commit. Each test name says
// what the page, the host or the reader does and what must happen.

import { test } from "node:test";
import assert from "node:assert/strict";
import { CHECK_GAP_MS, SAVE_FAILED_WORDS, keepDraft } from "../../site/shared/sitesync.js";
import { find, open, tags } from "./stand-ins.mjs";

const OLD = "0123456789abcdef0123456789abcdef01234567";
const NEW = "89abcdef0123456789abcdef0123456789abcdef";

const stamped = (changelog = "sitesync-changelog.html") => [
  ["sitesync-label", "v1.0.0 (2026-12-01)"],
  ["sitesync-commit", OLD],
  ["sitesync-changelog", changelog],
];

const stamp = (fields = {}) =>
  JSON.stringify({ v: 1, site: "coach", source_commit: NEW, version: "v1.1.0", label: "v1.1.0 (2026-12-30)", source_date_epoch: 1798675200, ...fields });

/** Open a stamped Pages page; `files` adds or replaces files the host serves. */
function pagesPage({ files = {}, copy = "pages", host, metas = stamped() } = {}) {
  return open({ copy, host, body: true, metas, files: { "sitesync-build.json": stamp({ source_commit: OLD }), ...files } });
}

const stampFetches = (fetch) => fetch.calls.filter((c) => c.url.endsWith("/sitesync-build.json"));
const notice = (site) => site.env.document.querySelector(".sitesync-update");

/** Let the check's promises settle. */
const settle = () => new Promise((r) => setImmediate(r));

async function focus(page) {
  page.window.fire("focus");
  await settle();
}

test("an unchanged version shows no notice", async () => {
  const page = await pagesPage();
  await focus(page);
  assert.equal(stampFetches(page.fetch).length, 1);
  assert.equal(notice(page.site), null);
});

test("a newer build shows a notice naming its label, as text", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  await focus(page);
  const n = notice(page.site);
  assert.ok(n, "no notice");
  assert.match(n.textContent, /A new version of this page is available: v1\.1\.0 \(2026-12-30\)\./);
  assert.equal(n.getAttribute("role"), "status");
  assert.deepEqual(find(n, "button").map((b) => b.textContent), ["Update now", "Not now"]);
  assert.equal(page.reloads.count, 0);
});

test("the stamp is fetched from the build's own folder, same origin, with no cache", async () => {
  const page = await pagesPage({ metas: stamped("../sitesync-changelog.html") });
  await focus(page);
  const [call] = stampFetches(page.fetch);
  assert.equal(call.url, "https://site.example/sitesync-build.json");
  assert.deepEqual(call.init, { cache: "no-store", credentials: "same-origin", redirect: "error" });
});

test("a page becoming visible checks; a hidden page does not", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  const d = page.site.env.document;
  d.visibilityState = "hidden";
  d.fire("visibilitychange");
  await settle();
  assert.equal(stampFetches(page.fetch).length, 0);
  d.visibilityState = "visible";
  d.fire("visibilitychange");
  await settle();
  assert.equal(stampFetches(page.fetch).length, 1);
  assert.ok(notice(page.site));
});

test("a stamp whose label carries markup is refused, and a notice never holds markup", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp({ label: "<img src=x onerror=alert(1)>" }) } });
  await focus(page);
  assert.equal(notice(page.site), null);
  const ok = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  await focus(ok);
  assert.deepEqual(tags(notice(ok.site)), ["DIV", "P", "DIV", "BUTTON", "BUTTON", "P"]);
});

test("an invalid or malformed stamp shows no notice and no error", async () => {
  for (const body of [
    "not json",
    "null",
    "[]",
    JSON.stringify({ v: 2, site: "coach", source_commit: NEW, label: "v2" }),
    stamp({ source_commit: "abc" }),
    stamp({ source_commit: NEW.toUpperCase() }),
    stamp({ label: "" }),
    stamp({ label: "x".repeat(81) }),
    stamp({ label: 7 }),
    stamp({ site: "another-site" }),
    stamp({ padding: "x".repeat(20_000) }),
  ]) {
    const page = await pagesPage({ files: { "sitesync-build.json": body } });
    await focus(page);
    assert.equal(notice(page.site), null, body.slice(0, 80));
    assert.equal(page.site.env.document.body.textContent.includes("sitesync:"), false);
  }
});

test("an unavailable stamp, a 404 or a network error, shows no notice", async () => {
  const missing = await open({ copy: "pages", body: true, metas: stamped() });
  await focus(missing);
  assert.equal(stampFetches(missing.fetch).length, 1);
  assert.equal(notice(missing.site), null);

  const down = await open({
    copy: "pages",
    body: true,
    metas: stamped(),
    routes: { "/s/sitesync-build.json": async () => { throw new TypeError("Failed to fetch"); } },
  });
  await focus(down);
  assert.equal(notice(down.site), null);
});

test("focus and visibility together, or many focuses, fetch once until the gap has passed", async () => {
  const page = await open({
    copy: "pages",
    body: true,
    metas: stamped(),
    routes: { "/s/sitesync-build.json": async () => { throw new TypeError("Failed to fetch"); } },
  });
  for (let i = 0; i < 20; i++) {
    page.window.fire("focus");
    page.site.env.document.fire("visibilitychange");
  }
  await settle();
  assert.equal(stampFetches(page.fetch).length, 1);
  await focus(page);
  assert.equal(stampFetches(page.fetch).length, 1, "a failed check is not retried before the gap");
  assert.equal(CHECK_GAP_MS, 60_000);
  page.timer.fireAll();
  await focus(page);
  assert.equal(stampFetches(page.fetch).length, 2);
});

test("the Claude and ChatGPT copies fetch no stamp and add no listener", async () => {
  for (const [copy, host] of [["claude", "claude"], ["chatgpt", "chatgpt"], ["claude", undefined], ["pages", "claude"], ["pages", "chatgpt"]]) {
    const page = await pagesPage({ copy, host, files: { "sitesync-build.json": stamp() } });
    await focus(page);
    page.site.env.document.fire("visibilitychange");
    await settle();
    assert.equal(page.site.update, null, `${copy} on ${host}`);
    assert.deepEqual(stampFetches(page.fetch), [], `${copy} on ${host}`);
    assert.equal(page.window.listeners.focus, undefined);
    assert.equal(page.site.env.document.listeners.visibilitychange, undefined);
  }
});

test("a page without a stamp or changelog tag fetches no stamp", async () => {
  for (const metas of [[], [["sitesync-label", "v1"], ["sitesync-commit", OLD]]]) {
    const page = await pagesPage({ metas, files: { "sitesync-build.json": stamp() } });
    await focus(page);
    assert.equal(page.site.update, null);
    assert.deepEqual(stampFetches(page.fetch), []);
  }
});

test("a newer build never reloads the page by itself", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  await focus(page);
  page.timer.fireAll();
  await focus(page);
  page.timer.fireAll();
  await settle();
  assert.ok(notice(page.site));
  assert.equal(page.reloads.count, 0);
});

test("Update now saves first, then reloads", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  const order = [];
  page.site.saveBeforeUpdate(async () => {
    await settle();
    order.push(`saved at ${page.reloads.count} reloads`);
  });
  await focus(page);
  const [now] = find(notice(page.site), "button");
  await now.click();
  assert.deepEqual(order, ["saved at 0 reloads"]);
  assert.equal(page.reloads.count, 1);
});

test("a failed save keeps the reader on the page and says so", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  page.site.saveBeforeUpdate(() => {
    throw new Error("QuotaExceededError");
  });
  await focus(page);
  const n = notice(page.site);
  const [now, later] = find(n, "button");
  await now.click();
  assert.equal(page.reloads.count, 0);
  assert.match(n.textContent, new RegExp(SAVE_FAILED_WORDS.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
  assert.equal(now.disabled, false);
  assert.equal(later.disabled, false);
});

test("Not now hides the notice, and the same build does not bring it back", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  await focus(page);
  const [, later] = find(notice(page.site), "button");
  await later.click();
  assert.equal(notice(page.site), null);
  page.timer.fireAll();
  await focus(page);
  assert.equal(notice(page.site), null);
  page.files["sitesync-build.json"] = stamp({ source_commit: "fedcba9876543210fedcba9876543210fedcba98", label: "v1.2.0 (2026-12-31)" });
  page.timer.fireAll();
  await focus(page);
  assert.match(notice(page.site).textContent, /v1\.2\.0/);
});

test("stop removes the listeners", async () => {
  const page = await pagesPage({ files: { "sitesync-build.json": stamp() } });
  page.site.update.stop();
  await focus(page);
  assert.deepEqual(stampFetches(page.fetch), []);
});

// ---------- keepDraft ----------

function memoryStorage() {
  const m = new Map();
  return {
    m,
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => m.set(k, String(v)),
    removeItem: (k) => m.delete(k),
  };
}

test("a kept draft comes back into an empty field after a reload, once", () => {
  const storage = memoryStorage();
  const before = { value: "half a message" };
  keepDraft(before, "draft", storage).save();
  const after = { value: "" };
  keepDraft(after, "draft", storage);
  assert.equal(after.value, "half a message");
  assert.equal(storage.m.has("draft"), false);
});

test("a kept draft never overwrites text already in the field", () => {
  const storage = memoryStorage();
  storage.setItem("draft", "old");
  const field = { value: "typed" };
  keepDraft(field, "draft", storage);
  assert.equal(field.value, "typed");
});

test("saving a draft the browser refuses throws, so the update stops", () => {
  const storage = { ...memoryStorage(), setItem: () => { throw new Error("QuotaExceededError"); } };
  const draft = keepDraft({ value: "words" }, "draft", storage);
  assert.throws(() => draft.save(), /QuotaExceededError/);
});

test("clear forgets a kept draft, as after the text is sent", () => {
  const storage = memoryStorage();
  const field = { value: "sent" };
  const draft = keepDraft(field, "draft", storage);
  draft.save();
  draft.clear();
  assert.equal(storage.m.has("draft"), false);
});
