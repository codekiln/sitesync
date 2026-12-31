// The offline-sync cases the host's contract decides, which need no outbox:
// the scenarios "Duplicate delivery", "Catching up after a flight", "The
// store was replaced" and "Two devices change one setting" in
// openspec/specs/offline-sync/spec.md, and "Two devices append to one
// reader document", whose steps are in append-case.mjs.
//
//   node tests/browser/contract.mjs
//
// `mise run browser:contract` builds the binaries first. The cases run
// against two hosts: sitesync-fake-sync-host, and the sample ChatGPT Site
// Worker route in tests/browser/sample-worker/, run on this machine by its
// serve.mjs. Against each host, each case runs twice, each time against a
// new host and a new browser profile: once against a host that keeps the
// contract, where it must pass, and once against a host told to break the
// one rule the case checks, where it must fail on that rule. The second run
// shows the case can catch a host that does not keep its rule; for the
// sample route, the break is a change to the route's own code. driver.mjs
// says how the run stays on this machine. Every account, message and
// setting is made up.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import * as twoDevicesAppend from "./append-case.mjs";
import { Browser, Host, copySite, fail, gitSite, lines, pullThroughFakeAdapter, removeScratch, scratch } from "./driver.mjs";

/** A check of one host rule failed. */
class RuleBroken extends Error {
  constructor(rule, msg) {
    super(msg);
    this.rule = rule;
  }
}

function keeps(rule, ok, msg) {
  if (!ok) throw new RuleBroken(rule, msg);
}

/** The cursor the tab's local store holds for `collection`, for its signed-in account. */
const savedCursor = (tab, collection) => tab.eval(`window.smoke.cursor(${JSON.stringify(collection)})`);
const hostMessagesShown = (tab) =>
  tab.eval(`[...document.querySelectorAll('#messages li[data-from="host"]')].map((l) => l.dataset.id)`);

// The hosts the cases run against, as Host.start names them.
const HOSTS = ["fake", "sample-worker"];
const HOST_NAMES = { fake: "sitesync-fake-sync-host", "sample-worker": "the sample ChatGPT Site Worker route" };

const CASES = [
  {
    name: "Duplicate delivery",
    rule: "apply_twice",
    hostArgs: (dir) => ["--rows", join(dir, "rows")],
    async run({ host, profile, dir }) {
      const git = gitSite(dir);
      const gitFile = join(git.site, "data/messages.jsonl");
      const before = lines(gitFile).length;

      const tab = await profile.tab(`${host.origin}/`);
      await host.control({ deliver_twice: 1 });
      await tab.post("A made-up message the network delivers twice.");
      const sent = await tab.eval(`window.smoke.writes.at(-1)`);
      keeps("apply_twice", sent.answer.ok === true, `the first answer: ${JSON.stringify(sent.answer)}`);

      // The page sends the same write, with the same mutation id, again.
      const again = await tab.eval(`fetch("/api/write", {
        method: "POST",
        headers: { "content-type": "application/json", "x-fake-author": "reader-fake-1" },
        body: ${JSON.stringify(JSON.stringify(sent.body))},
      }).then(async (r) => ({ status: r.status, answer: await r.json() }))`);
      keeps("apply_twice", again.status === 200 && again.answer.ok === true, `the second answer: ${JSON.stringify(again)}`);

      const held = (await host.all("messages")).rows;
      keeps("apply_twice", held.length === 1, `the host holds ${held.length} rows for one mutation id`);
      keeps("apply_twice", again.answer.row.id === held[0].id, "the second answer names another row");
      const same = (a, b) => a.version === b.version && a.seq === b.seq && JSON.stringify(a.fields) === JSON.stringify(b.fields);
      keeps("apply_twice", same(again.answer.row, sent.answer.row) && same(held[0], sent.answer.row), "the second delivery changed the row the first left");

      const out = pullThroughFakeAdapter(dir, git, join(dir, "rows"), "messages");
      const added = lines(gitFile).length - before;
      keeps("apply_twice", added === 1, `the pull added ${added} rows to git:\n${out}`);
      const newest = lines(gitFile).map((l) => JSON.parse(l)).find((r) => r.host_id === held[0].id);
      if (!newest) fail(`git has no row for ${held[0].id}:\n${out}`);
      return "the host held one row, both answers reported success, and the pull added one row to git";
    },
  },
  {
    name: "Catching up after a flight",
    rule: "read_from_start",
    async run({ host, profile }) {
      // The laptop reads `messages`, then goes offline.
      const laptop = await profile.tab(`${host.origin}/`);
      await laptop.post("A made-up message written before the flight.");
      const c = await savedCursor(laptop, "messages");
      await laptop.offline();
      await laptop.until(`document.body.dataset.state === "offline"`, "the laptop to see it is offline");

      // Another reader, in a second tab on the same profile, writes 30 messages.
      const other = await profile.tab(`${host.origin}/`);
      await other.signIn("reader-fake-2");
      const who = await laptop.eval(`document.getElementById("who").textContent`);
      if (who !== "reader-fake-1") fail(`signing in the second tab changed the first tab's account to ${who}`);
      for (let i = 1; i <= 30; i++) await other.post(`A made-up message written during the flight, ${i} of 30.`);
      const all = await host.all("messages");
      const written = all.rows.filter((r) => r.author.id === "reader-fake-2").map((r) => r.id);
      if (written.length !== 30) fail(`the host holds ${written.length} messages from the other reader`);

      // The laptop reconnects and reads after its cursor.
      await laptop.online();
      await laptop.until(`document.body.dataset.state === "caught-up"`, "the laptop to catch up");
      const reads = await laptop.eval(`window.smoke.reads.filter((r) => r.collection === "messages" && r.from === ${JSON.stringify(c)})`);
      if (reads.length !== 1) fail(`the laptop read after ${c} ${reads.length} times`);
      const got = reads[0].ids;
      keeps("read_from_start", got.length === 30, `the reads after ${c} returned ${got.length} messages, not 30`);
      keeps("read_from_start", JSON.stringify(got) === JSON.stringify(written), "the reads after the cursor are not the 30 messages, in order");
      keeps("read_from_start", reads[0].cursor === all.cursor, `the cursor after the reads is ${reads[0].cursor}, not ${all.cursor}`);
      const shown = await hostMessagesShown(laptop);
      if (shown.length !== 31) fail(`the laptop shows ${shown.length} host messages`);
      return `the reads after ${c} returned exactly the 30 messages and a cursor after the last`;
    },
  },
  {
    name: "The store was replaced",
    rule: "accept_any_store",
    async run({ host, profile }) {
      const tab = await profile.tab(`${host.origin}/`);
      await tab.post("A made-up message in the old store.");
      await tab.post("A second made-up message in the old store.");
      const old = await savedCursor(tab, "messages");
      const storeOf = (cursor) => cursor.slice(0, cursor.lastIndexOf(":"));
      if (!storeOf(old)) fail(`the saved cursor ${old} names no store`);
      await tab.close();

      // The copy is published again to a new store, refilled with the same rows.
      await host.control({ new_store: true });

      // The reader reopens the page, which presents the old store's cursor.
      const reopened = await profile.tab(`${host.origin}/`);
      const reread = await reopened.eval(`window.smoke.reread.filter((r) => r.collection === "messages")`);
      keeps("accept_any_store", reread.length === 1 && reread[0].cursor === old, `the host did not refuse the cursor ${old}`);
      const now = await savedCursor(reopened, "messages");
      keeps("accept_any_store", storeOf(now) && storeOf(now) !== storeOf(old), `the cursor after reopening is ${now}`);
      const shown = await hostMessagesShown(reopened);
      const held = (await host.all("messages")).rows.map((r) => r.id);
      if (JSON.stringify(shown) !== JSON.stringify(held)) fail(`the page shows ${JSON.stringify(shown)}, the host holds ${JSON.stringify(held)}`);
      return `the host refused ${old}, and the reopened page read messages again from the start`;
    },
  },
  {
    name: "Two devices change one setting",
    rule: "ignore_base",
    async run({ host, profile }) {
      const id = "settings-git-lobby";
      const laptop = await profile.tab(`${host.origin}/`);
      await laptop.setNotify("mentions");
      await laptop.until(`document.body.dataset.state === "saved"`, "the setting to be saved");

      // The laptop changes the setting offline.
      await laptop.offline();
      await laptop.setNotify("none");
      await laptop.until(`document.body.dataset.state === "unsent"`, "the setting to wait for the network");

      // The same reader changes it on a phone, online.
      await host.control({ change: { collection: "settings", id, fields: { channel: "git:lobby", notify: "all" } } });
      const phone = (await host.all("settings")).rows.find((r) => r.id === id);

      // The laptop reconnects and sends its write against the version it saw.
      await laptop.online();
      await laptop.until(`["conflict", "saved"].includes(document.body.dataset.state)`, "the host to answer the laptop");
      const state = await laptop.state();
      keeps("ignore_base", state === "conflict", `the laptop's write was ${state}, not refused`);
      const after = (await host.all("settings")).rows.find((r) => r.id === id);
      keeps("ignore_base", after.version === phone.version && after.fields.notify === "all", `the host's row became ${JSON.stringify(after)}`);
      const shown = await laptop.eval(`({ ...document.getElementById("conflict").dataset })`);
      if (shown.host !== "all" || shown.mine !== "none") fail(`the laptop shows ${JSON.stringify(shown)}`);
      return "the host refused the laptop's write and returned the phone's row";
    },
  },
  {
    name: twoDevicesAppend.NAME,
    rule: "append_replaces",
    run: (ctx) => twoDevicesAppend.run({ ...ctx, writes: "rows", check: (ok, msg) => keeps("append_replaces", ok, msg) }),
  },
];

async function main() {
  const top = scratch("browser-contract");
  let browser;
  let failed = 0;
  try {
    browser = await Browser.start(top);
    console.log(`browser ${browser.product}`);
    for (const kind of HOSTS) {
      console.log(`host ${HOST_NAMES[kind]}`);
      for (const c of CASES) {
        for (const broken of [false, true]) {
          const dir = join(top, `${kind}-${c.rule}-${broken ? "broken" : "kept"}`);
          mkdirSync(dir);
          const host = await Host.start(copySite(join(dir, "site")), c.hostArgs ? c.hostArgs(dir) : [], kind);
          const profile = await browser.profile();
          try {
            if (broken) await host.control({ break: c.rule });
            let said;
            let err;
            try {
              said = await c.run({ host, profile, dir, browser });
            } catch (e) {
              err = e;
            }
            if (!broken && err) throw err;
            if (!broken) console.log(`ok  ${c.name}: ${said}`);
            else if (err instanceof RuleBroken && err.rule === c.rule) console.log(`ok  ${c.name} fails against a host that breaks ${c.rule}: ${err.message}`);
            else if (err) throw new Error(`against a host that breaks ${c.rule} it failed for another reason: ${err.message}`);
            else throw new Error(`it passed against a host that breaks ${c.rule}`);
          } catch (e) {
            failed++;
            console.error(`FAIL ${c.name} (${HOST_NAMES[kind]}): ${e.message}`);
          } finally {
            await profile.close().catch(() => {});
            await host.stop();
          }
        }
      }
    }
  } finally {
    await browser?.stop();
    removeScratch(top);
  }
  if (failed) fail(`${failed} of ${HOSTS.length * CASES.length * 2} runs failed`);
  console.log("browser contract: ok");
}

main().catch((e) => {
  console.error(`browser contract: ${e.message}`);
  process.exit(1);
});
