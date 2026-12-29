// The offline-sync cases the browser module's conflict view, account
// storage, uploads and app shell decide: the scenarios "Conflict recovery",
// "Sign-out with unsent writes", "Another account signs in", "Two sites on
// one origin", "A photo sent offline" and "Opening the app offline after an
// update" in
// openspec/changes/add-offline-sync-contract/specs/offline-sync/spec.md.
//
//   node tests/browser/local.mjs
//
// `mise run browser:local` builds the binaries first. Each case runs once,
// against a new fake host that keeps the contract and a new browser profile.
// A check that fails names the spec requirement it checks.
//
// Task 4.4b made the photo case pass, task 4.4a the account cases, task
// 4.3 "Conflict recovery" and task 4.1 the app-shell case.
// xfail.mjs runs them and holds each to expected-failures.json: every
// listed case must fail on the requirement its entry names, and every other
// case must pass. The task that makes a case pass deletes its entry.
// driver.mjs says how the run stays on this machine. Every account,
// message, setting and file is made up; the photo is bytes of text, not an
// image.
import { createHash } from "node:crypto";
import { cpSync, existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { copySite } from "./driver.mjs";
import { SETTLED, keptOffline, needs, runCases, shown, showsUnsent, within } from "./xfail.mjs";

const REFUSED_SHOWN = "A refused write is shown, never dropped";
const ONE_ACCOUNT = "Local data belongs to one account";
const UPLOAD_FIRST = "An upload is sent before the row that names it";
const ONE_BUILD = "The app shell matches one build";

const ACCOUNT = "reader-fake-1";
const sha256 = (data) => createHash("sha256").update(data).digest("hex");

/** Every name the browser holds for the page's origin: databases, caches and localStorage keys. */
const localData = (tab) =>
  tab.eval(`(async () => ({
    dbs: (await indexedDB.databases()).map((d) => d.name).sort(),
    caches: (await caches.keys()).sort(),
    local: Object.keys(localStorage).sort(),
  }))()`);

/** The URLs each cache whose name starts with `prefix` holds. */
const cachedFiles = (tab, prefix) =>
  tab.eval(`(async () => {
    const out = {};
    for (const name of await caches.keys()) {
      if (!name.startsWith(${JSON.stringify(prefix)})) continue;
      out[name] = (await (await caches.open(name)).keys()).map((r) => r.url).sort();
    }
    return out;
  })()`);

/** The names in `data` that belong to `account`: its id or its key, the SHA-256 of its id. */
function accountNames(data, account) {
  const key = sha256(account);
  return [...data.dbs, ...data.caches, ...data.local].filter((n) => n.includes(account) || n.includes(key));
}

/** The first file the page gave the reader in `dir`, once Chrome has finished it. */
async function download(dir, ms = 5_000) {
  const end = Date.now() + ms;
  for (;;) {
    const done = existsSync(dir) ? readdirSync(dir).filter((f) => !f.endsWith(".crdownload")) : [];
    // Chrome on Linux can create the final name empty before it has written
    // the file, so wait until the file holds the whole JSON the page saves.
    if (done.length) {
      const text = readFileSync(join(dir, done[0]), "utf8");
      try {
        JSON.parse(text);
        return text;
      } catch {
        // Not written yet.
      }
    }
    if (Date.now() > end) return null;
    await new Promise((r) => setTimeout(r, 50));
  }
}

/** Check that the page offers a sign-out at all. */
async function offersSignOut(tab) {
  const has = await tab.eval(`!!document.getElementById("signout")`);
  needs(ONE_ACCOUNT, has, "the page offers no sign-out (#signout)");
}

/**
 * Sign the tab out. A page with unsent writes offers to send them or save
 * them to a file: `choice` picks "send" or "save".
 */
async function signOut(tab, choice) {
  await offersSignOut(tab);
  await tab.eval(`document.getElementById("signout").click()`);
  const offered = await within(tab, `document.body.dataset.state === "sign-out-offer"`);
  needs(ONE_ACCOUNT, offered, `the page signed out with unsent writes and offered nothing: state ${await tab.state()}`);
  const both = await tab.eval(`["send", "save"].every((o) => document.querySelector('#unsent-offer button[data-offer="' + o + '"]'))`);
  needs(ONE_ACCOUNT, both, "the offer does not let the reader both send the unsent writes and save them to a file");
  await tab.eval(`document.querySelector('#unsent-offer button[data-offer="${choice}"]').click()`);
  needs(ONE_ACCOUNT, await within(tab, `document.body.dataset.state === "signed-out"`), `the page did not finish signing out: state ${await tab.state()}`);
}

/** Write `n` made-up messages with the network off; return the states the page ended them in. */
async function writeOffline(tab, n, words) {
  await tab.offline();
  const states = [];
  for (let i = 1; i <= n; i++) states.push(await tab.post(`A made-up message ${words}, ${i} of ${n}.`, SETTLED));
  return states;
}

/** Give a copy of the synthetic site a build label in each of its files. */
function stamp(site, label) {
  writeFileSync(join(site, "sitesync-build.json"), `${JSON.stringify({ v: 1, site: "smoke", version: label, label })}\n`);
  const html = readFileSync(join(site, "index.html"), "utf8").replace(
    /(<meta charset="utf-8">)(\n  <meta name="sitesync-label" content="[^"]*">)?/,
    `$1\n  <meta name="sitesync-label" content="${label}">`,
  );
  writeFileSync(join(site, "index.html"), html);
  const js = readFileSync(join(site, "smoke.js"), "utf8").replace(/^(window\.smokeBuild = .*\n)?/, `window.smokeBuild = ${JSON.stringify(label)};\n`);
  writeFileSync(join(site, "smoke.js"), js);
}

const CASES = [
  {
    name: "Conflict recovery",
    async run({ host, profile }) {
      const id = "settings-git-lobby";
      const laptop = await profile.tab(`${host.origin}/`);
      await laptop.setNotify("mentions");
      await laptop.until(`document.body.dataset.state === "saved"`, "the setting to be saved");
      await laptop.offline();
      await laptop.setNotify("none");
      await laptop.until(`document.body.dataset.state === "unsent"`, "the setting to wait for the network");
      // The same reader changes the setting on a phone, online.
      await host.control({ change: { collection: "settings", id, fields: { channel: "git:lobby", notify: "all" } } });
      const phone = (await host.all("settings")).rows.find((r) => r.id === id);

      await laptop.online();
      await laptop.until(`document.body.dataset.state === "conflict"`, "the host to refuse the laptop's write");
      const both = async (tab) => tab.eval(`({ ...document.getElementById("conflict").dataset })`);
      const seen = await both(laptop);
      needs(REFUSED_SHOWN, seen.host === "all" && seen.mine === "none", `the laptop shows ${JSON.stringify(seen)}, not both topics`);
      const choices = await laptop.eval(`["mine", "discard"].map((c) => !!document.querySelector('#conflict button[data-choose="' + c + '"]'))`);
      needs(REFUSED_SHOWN, choices.every(Boolean), "the page shows both versions but offers no way to send its own again (#conflict button[data-choose=mine]) or discard it (data-choose=discard)");

      // The reader's version is kept: it is still offered after the tab is reopened.
      await laptop.close();
      const reopened = await profile.tab(`${host.origin}/`);
      const kept = await within(reopened, `document.getElementById("conflict").dataset.mine === "none"`);
      needs(REFUSED_SHOWN, kept, "after the tab was reopened the page no longer holds the reader's refused version");

      await reopened.eval(`document.querySelector('#conflict button[data-choose="mine"]').click()`);
      await reopened.until(`["saved", "conflict"].includes(document.body.dataset.state)`, "the host to answer the reader's version");
      needs(REFUSED_SHOWN, (await reopened.state()) === "saved", "the host refused the reader's version again: it was not sent against the phone's version");
      const last = (await reopened.sentWrites()).filter((w) => w.body.collection === "settings").at(-1);
      needs(REFUSED_SHOWN, last?.body.base === phone.version, `the new write named version ${last?.body.base}, not the phone's ${phone.version}`);
      const after = (await host.all("settings")).rows.find((r) => r.id === id);
      needs(REFUSED_SHOWN, after.fields.notify === "none" && after.version === phone.version + 1, `the host's row became ${JSON.stringify(after)}`);
      return `the laptop showed both topics, kept its own across a reopen, and sent it against version ${phone.version}, which the host applied`;
    },
  },
  {
    name: "Sign-out with unsent writes",
    async run({ host, profile, dir }) {
      const tab = await profile.tab(`${host.origin}/`);
      await tab.post("A made-up message sent before signing out.");
      const states = await writeOffline(tab, 2, "left unsent at sign-out");
      const saved = join(dir, "downloads");
      await profile.saveDownloadsTo(saved);
      await offersSignOut(tab);
      const ids = await keptOffline(tab, ONE_ACCOUNT, states);

      await signOut(tab, "save");
      const file = await download(saved);
      needs(ONE_ACCOUNT, file !== null, "the page gave the reader no file of the unsent writes");
      const missing = ids.filter((id) => !file.includes(id));
      needs(ONE_ACCOUNT, missing.length === 0, `the saved file lacks unsent writes ${JSON.stringify(missing)}`);

      const left = accountNames(await localData(tab), ACCOUNT);
      needs(ONE_ACCOUNT, left.length === 0, `after sign-out the browser still holds ${JSON.stringify(left)} for ${ACCOUNT}`);
      const held = (await host.all("messages")).rows.length;
      needs(ONE_ACCOUNT, held === 1, `the host holds ${held} messages; saving to a file must send nothing`);
      return "the page offered to send or save both unsent messages, saved them to a file, and left nothing of the account";
    },
  },
  {
    name: "Another account signs in",
    async run({ host, profile, dir }) {
      const tab = await profile.tab(`${host.origin}/`);
      await tab.post("A made-up message the first account read from the host.");
      const states = await writeOffline(tab, 1, "the first account left unsent");
      await offersSignOut(tab);
      await keptOffline(tab, ONE_ACCOUNT, states);
      await profile.saveDownloadsTo(join(dir, "downloads"));
      await signOut(tab, "save");

      // A second account signs in on the same browser, still offline, so
      // anything the page shows beyond git's rows came from local storage.
      await tab.signIn("reader-fake-2");
      const fromHost = await shown(tab, "host");
      const unsent = await shown(tab, "outbox");
      needs(ONE_ACCOUNT, fromHost.length === 0 && unsent.length === 0, `the second account sees the first account's rows ${JSON.stringify(fromHost)} and unsent writes ${JSON.stringify(unsent)}`);
      const left = accountNames(await localData(tab), ACCOUNT);
      needs(ONE_ACCOUNT, left.length === 0, `the browser still holds ${JSON.stringify(left)} for ${ACCOUNT}`);
      return "the second account saw none of the first account's rows or unsent writes";
    },
  },
  {
    name: "Two sites on one origin",
    // Two sitesync sites under one address, as on one GitHub Pages origin.
    site(dir) {
      const pages = join(dir, "pages");
      copySite(join(pages, "a"));
      copySite(join(pages, "b"));
      const manifest = join(pages, "b/sitesync.json");
      writeFileSync(manifest, readFileSync(manifest, "utf8").replace(`"site": "smoke"`, `"site": "smoke-b"`));
      return pages;
    },
    async run({ host, profile, dir }) {
      const a = await profile.tab(`${host.origin}/a/`);
      const b = await profile.tab(`${host.origin}/b/`);
      await a.post("A made-up message on the first site.");
      await b.post("A made-up message on the second site.");
      await b.shellHeld();
      const aStates = await writeOffline(a, 1, "left unsent on the first site");
      const bStates = await writeOffline(b, 1, "left unsent on the second site");
      await offersSignOut(a);
      await keptOffline(a, ONE_ACCOUNT, aStates);
      const [bId] = await keptOffline(b, ONE_ACCOUNT, bStates);

      const prefix = "sitesync:smoke-b:";
      const ofB = (d) => [...d.dbs, ...d.caches].filter((n) => n.startsWith(prefix));
      const before = { names: ofB(await localData(b)), files: await cachedFiles(b, prefix) };
      needs(ONE_ACCOUNT, before.names.length > 0, `the second site keeps no database or cache named ${prefix}`);
      await profile.saveDownloadsTo(join(dir, "downloads"));
      await signOut(a, "save");

      const after = { names: ofB(await localData(b)), files: await cachedFiles(b, prefix) };
      needs(ONE_ACCOUNT, JSON.stringify(after) === JSON.stringify(before), `signing out of the first site changed the second's data: ${JSON.stringify(before)} became ${JSON.stringify(after)}`);
      await b.close();
      const reopened = await profile.tab(`${host.origin}/b/`, { offline: true });
      const still = (await within(reopened, showsUnsent(1))) && (await shown(reopened, "outbox"))[0] === bId;
      needs(ONE_ACCOUNT, still, "the second site lost its unsent message when the reader signed out of the first");
      return "signing out of the first site left the second site's databases, cached files and unsent message unchanged";
    },
  },
  {
    name: "A photo sent offline",
    async run({ host, profile, dir }) {
      const photo = join(dir, "photo.png");
      const bytes = Buffer.from("Made-up bytes standing in for a photo; not an image.\n");
      writeFileSync(photo, bytes);
      const hash = sha256(bytes);

      const tab = await profile.tab(`${host.origin}/`);
      await tab.offline();
      const input = await tab.eval(`document.querySelector('#post input[type="file"]#photo') !== null`);
      needs(UPLOAD_FIRST, input, "the page offers no way to attach a photo to a message (#photo)");
      await tab.attach("#photo", photo);
      const state = await tab.post("A made-up message with a photo, written offline.", SETTLED);
      const [id] = await keptOffline(tab, UPLOAD_FIRST, [state]);

      // The host fails the first upload outright and loses the answer to
      // the second, after storing the file, so the outbox must try again
      // with the row still waiting.
      await host.control({ fail_uploads: 1, drop_upload_answers: 1 });
      await tab.online();
      await tab.until(`document.body.dataset.state === "caught-up"`, "the page to catch up");
      const stored = await host.uploads();
      needs(UPLOAD_FIRST, stored.length === 1, `the host stores ${stored.length} files for one photo`);
      const [file] = stored;
      needs(UPLOAD_FIRST, file.sha256 === hash && sha256(Buffer.from(file.hex, "hex")) === hash, `the host stores the photo under ${file.sha256}, not its SHA-256 ${hash}`);
      const row = (await host.all("messages")).rows.find((r) => r.id === id);
      needs(UPLOAD_FIRST, row?.fields.photo === file.ref, `the message row names ${row?.fields.photo}, not the host's reference ${file.ref}`);

      // The failed upload was tried again: a 503, a lost answer, then the
      // host's answer naming the file it already held.
      const sent = await tab.sentUploads();
      const failed = sent.filter((u) => !u.answer?.ok);
      const uploads = sent.filter((u) => u.answer?.ok);
      needs(UPLOAD_FIRST, failed.length >= 2 && uploads.length >= 1, `after a failed upload and a lost answer the page sent ${sent.length} uploads, ${uploads.length} confirmed`);
      needs(UPLOAD_FIRST, file.deliveries === 2, `the host received the stored photo ${file.deliveries} times, not twice (once lost, once confirmed)`);

      // No row for the message, and no row naming a file, was sent before
      // the host confirmed that file.
      const confirmedAt = Math.min(...uploads.map((u) => u.endedAt));
      for (const w of await tab.sentWrites()) {
        if (w.body.mutation === id) {
          needs(UPLOAD_FIRST, w.sentAt >= confirmedAt, "the message row was sent before the host confirmed its photo");
          needs(UPLOAD_FIRST, w.body.fields?.photo === file.ref, `the message row was sent naming ${w.body.fields?.photo}, not the host's reference`);
        }
        const ref = w.body.fields?.photo;
        if (!ref) continue;
        const first = uploads.find((u) => u.answer.ref === ref);
        needs(UPLOAD_FIRST, first && first.endedAt <= w.sentAt, `a row naming ${ref} was sent before the host confirmed that file`);
      }
      // No row on the host names a file the host lacks.
      const refs = new Set(stored.map((u) => u.ref));
      for (const r of (await host.all("messages")).rows) {
        if (r.fields.photo !== undefined) needs(UPLOAD_FIRST, refs.has(r.fields.photo), `the host holds a row naming ${r.fields.photo}, a file it lacks`);
      }
      // Once the host holds the file, the browser keeps no copy of it.
      const held = await tab.eval(`(async () => {
        const db = await new Promise((ok, no) => { const r = indexedDB.open(${JSON.stringify("sitesync:smoke:" + sha256(ACCOUNT))}); r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); });
        const n = await new Promise((ok) => { const r = db.transaction("uploads").objectStore("uploads").count(); r.onsuccess = () => ok(r.result); });
        db.close();
        return n;
      })()`);
      needs(UPLOAD_FIRST, held === 0, `the browser still holds ${held} files after the host confirmed them`);
      return `the host stored the photo once as ${file.ref} after a failed upload and a lost answer, and the row naming it came after`;
    },
  },
  {
    name: "Opening the app offline after an update",
    site(dir) {
      const site = copySite(join(dir, "site"));
      stamp(site, "fake-build-1");
      return site;
    },
    async run({ host, profile, site }) {
      const first = await profile.tab(`${host.origin}/`);
      const ready = `navigator.serviceWorker.getRegistration().then((r) => !!(r && r.active))`;
      needs(ONE_BUILD, await within(first, ready, 2_000), "no service worker holds the app shell after the page opened online");
      await first.close();

      // A new build is published while the browser holds the old one.
      const next = join(site, "..", "next");
      cpSync(site, next, { recursive: true });
      stamp(next, "fake-build-2");
      const row = { author_name: "Sample Reader", channel: "git:lobby", created_at: "2026-01-03T10:00:00Z", host: "fakehost", host_id: "fake-msg-0002", id: "fakehost:fake-msg-0002", text: "A made-up message only the new build holds." };
      writeFileSync(join(next, "data/messages.jsonl"), `${readFileSync(join(next, "data/messages.jsonl"), "utf8")}${JSON.stringify(row)}\n`);
      cpSync(next, site, { recursive: true });

      const tab = await profile.tab(`${host.origin}/`, { offline: true, ready: false });
      needs(ONE_BUILD, !tab.navError, `the page did not open offline: ${tab.navError}`);
      await tab.ready();
      const labels = await tab.eval(`(async () => ({
        html: document.querySelector('meta[name="sitesync-label"]')?.content,
        js: window.smokeBuild,
        stamp: (await (await fetch("sitesync-build.json")).json()).label,
      }))()`);
      const mixed = Object.entries(labels).filter(([, l]) => l !== "fake-build-1");
      needs(ONE_BUILD, mixed.length === 0, `the page mixed builds: ${JSON.stringify(labels)}`);
      const rows = await shown(tab, "git");
      needs(ONE_BUILD, !rows.includes(row.id), "the page shows a row only the new build holds");

      // Back online, the worker caches the new build beside the open page's
      // old one. Another site's caches on this origin must survive it.
      const others = ["sitesync:smoke-b:fake-build-1", "sitesync:smoker:fake-build-1"];
      await tab.eval(`Promise.all(${JSON.stringify(others)}.map(async (n) => (await caches.open(n)).put("/b/index.html", new Response("another site"))))`);
      await tab.online();
      await tab.reload();
      const cached = `caches.has("sitesync:smoke:fake-build-2")`;
      needs(ONE_BUILD, await within(tab, cached, 5_000), "the worker did not cache the new build once the network returned");
      await tab.close();
      const updated = await profile.tab(`${host.origin}/`);
      const now = await updated.eval(`(async () => ({
        html: document.querySelector('meta[name="sitesync-label"]')?.content,
        js: window.smokeBuild,
        stamp: (await (await fetch("sitesync-build.json")).json()).label,
      }))()`);
      needs(ONE_BUILD, Object.values(now).every((l) => l === "fake-build-2"), `the next open did not use the new build: ${JSON.stringify(now)}`);
      needs(ONE_BUILD, (await shown(updated, "git")).includes(row.id), "the new build's row is missing");

      // A build whose list names a file the host lacks is never used.
      const broken = join(site, "..", "broken");
      cpSync(site, broken, { recursive: true });
      stamp(broken, "fake-build-3");
      const list = JSON.parse(readFileSync(join(broken, "sitesync-shell.json"), "utf8"));
      list.files.push("missing.js");
      writeFileSync(join(broken, "sitesync-shell.json"), JSON.stringify(list));
      cpSync(broken, site, { recursive: true });
      const tried = await updated.eval(`smoke.shell.then((s) => s.update())`);
      needs(ONE_BUILD, !tried.ok && /missing\.js/.test(tried.error), `the worker did not refuse a build with a missing file: ${JSON.stringify(tried)}`);
      await updated.reload();
      // The reload looks again; wait for that look to end too.
      await updated.eval(`smoke.shell.then((s) => s.update())`);
      const names = (await localData(updated)).caches;
      needs(ONE_BUILD, !names.includes("sitesync:smoke:fake-build-3"), `a build with a missing file was kept: ${names}`);
      needs(ONE_BUILD, (await updated.eval(`window.smokeBuild`)) === "fake-build-2", "a reload left the last complete build");
      needs(ONE_BUILD, !names.includes("sitesync:smoke:fake-build-1"), `the old build's cache outlived every page that used it: ${names}`);
      const lost = others.filter((n) => !names.includes(n));
      needs(ONE_BUILD, lost.length === 0, `replacing a build removed another site's cache: ${lost}`);

      // A worker the browser stopped reads the current build from its caches.
      await updated.stopWorkers();
      await updated.close();
      const restarted = await profile.tab(`${host.origin}/`, { offline: true, ready: false });
      needs(ONE_BUILD, !restarted.navError, `after the worker stopped, the page did not open offline: ${restarted.navError}`);
      await restarted.ready();
      needs(ONE_BUILD, (await restarted.eval(`window.smokeBuild`)) === "fake-build-2", "after the worker stopped, the page opened another build");
      return "the page opened offline entirely from the old build, the next open used the new one once it was complete, a build with a missing file was never used, other sites' caches survived, and a restarted worker kept the last complete build";
    },
  },
];

runCases("browser local", "local.mjs", CASES).catch((e) => {
  console.error(`browser local: ${e.message}`);
  process.exit(1);
});
