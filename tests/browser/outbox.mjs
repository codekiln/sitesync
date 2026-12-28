// The offline-sync cases the page's outbox decides: the scenarios "A message
// written offline", "A retry keeps the id", "A lost answer", "Reload while
// offline", "Two tabs reconnect together" and "A write that never reached
// the host" in
// openspec/changes/add-offline-sync-contract/specs/offline-sync/spec.md.
//
//   node tests/browser/outbox.mjs
//
// `mise run browser:outbox` builds the binaries first. Each case runs once,
// against a new fake host that keeps the contract and a new browser profile.
// A check that fails names the spec requirement it checks.
//
// The browser module has no outbox until task 4.2, so these cases fail
// today. expected-failures.json lists each case that must fail, and the
// requirement it must fail on. The run passes when every listed case fails
// on its requirement and every other case passes. It fails when a listed
// case passes, which means its entry should go, or fails for any other
// reason. Task 4.2 makes a case required by deleting its entry. driver.mjs
// says how the run stays on this machine. Every account and message is made
// up.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  Browser,
  Host,
  copySite,
  fail,
  gitSite,
  here,
  lines,
  pullThroughFakeAdapter,
  removeScratch,
  scratch,
} from "./driver.mjs";

/** A check of one spec requirement failed. */
class RuleMissing extends Error {
  constructor(requirement, msg) {
    super(msg);
    this.requirement = requirement;
  }
}

const MUTATION_ID = "Every write carries a mutation id chosen once";
const AT_MOST_ONCE = "A host applies each mutation id at most once";
const SURVIVES_RELOAD = "The outbox survives a reload";
const ONE_SENDER = "One sender per account and device";
const ONLY_THROUGH_HOST = "An offline write reaches git only through its host";

/** Why a case failed, naming the requirement when a check of one failed. */
const why = (e) => (e instanceof RuleMissing ? `missing "${e.requirement}": ${e.message}` : e.message);

function needs(requirement, ok, msg) {
  if (!ok) throw new RuleMissing(requirement, msg);
}

// The states a page ends a write in: confirmed, kept to send later, or lost.
const SETTLED = ["sent", "unsent", "not-sent"];
// How long a page may take to share or send its outbox before a check fails.
const SETTLE_MS = 5_000;

/** The ids of the messages a tab shows from one source: "git", "host" or "outbox". */
const shown = (tab, from) =>
  tab.eval(`[...document.querySelectorAll('#messages li[data-from="${from}"]')].map((l) => l.dataset.id)`);

/** True once `expression` holds in the tab, false if it does not within `ms`. */
async function within(tab, expression, ms = SETTLE_MS) {
  const end = Date.now() + ms;
  for (;;) {
    if (tab.errors.length) fail(`the page reported an error: ${JSON.stringify(tab.errors)}`);
    if (await tab.eval(expression)) return true;
    if (Date.now() > end) return false;
    await new Promise((r) => setTimeout(r, 25));
  }
}

const showsUnsent = (n) => `document.querySelectorAll('#messages li[data-from="outbox"]').length === ${n}`;

/** What a page did with a write it could not send, in words for a failure. */
const lost = (state) =>
  state === "not-sent" ? "the send failed and the page kept nothing" : `the page ended the write in state ${state}`;

/** An id the adapters accept, as design.md D5 asks of a mutation id. */
const validId = (id) => typeof id === "string" && /^[A-Za-z0-9_-]{1,64}$/.test(id);

/** Check that `tab` kept `n` messages written offline, and return their ids in the order shown. */
async function keptOffline(tab, requirement, states) {
  const n = states.length;
  // A page that lost a write has nothing to show; wait only for one that kept them.
  if (states.every((s) => s === "unsent")) await within(tab, showsUnsent(n));
  const kept = await shown(tab, "outbox");
  needs(
    requirement,
    states.every((s) => s === "unsent") && kept.length === n,
    `the page kept ${kept.length} of ${n} messages written offline as not yet sent: ${lost(states.find((s) => s !== "unsent") || "unsent")}`,
  );
  needs(requirement, kept.every(validId), `an unsent message's mutation id is not an id a host accepts: ${JSON.stringify(kept)}`);
  return kept;
}

/** Group a tab's sent writes by mutation id. */
function byMutation(writes) {
  const m = new Map();
  for (const w of writes) {
    const id = w.body.mutation;
    if (!m.has(id)) m.set(id, []);
    m.get(id).push(w);
  }
  return m;
}

const CASES = [
  {
    name: "A message written offline",
    async run({ host, profile }) {
      const tab = await profile.tab(`${host.origin}/`);
      await tab.offline();
      const state = await tab.post("A made-up message written offline.", SETTLED);
      const [id] = await keptOffline(tab, MUTATION_ID, [state]);
      const dbs = await tab.eval(`indexedDB.databases().then((d) => d.map((x) => x.name))`);
      needs(MUTATION_ID, dbs.some((n) => n.startsWith("sitesync:")), `no sitesync IndexedDB database holds the outbox: ${JSON.stringify(dbs)}`);
      needs(MUTATION_ID, (await host.all("messages")).rows.length === 0, "a message written offline reached the host");
      return `the message waits in the outbox as ${id}, marked as not yet sent`;
    },
  },
  {
    name: "A retry keeps the id",
    async run({ host, profile }) {
      const tab = await profile.tab(`${host.origin}/`);
      // The host applies the first delivery but its answer never arrives.
      await host.control({ drop_answers: 1 });
      const state = await tab.post("A made-up message whose first answer is lost.", ["sent", "not-sent"]);
      const writes = (await tab.sentWrites()).filter((w) => w.body.collection === "messages");
      needs(MUTATION_ID, writes.length >= 2, `the page sent the write ${writes.length} time(s) and did not try again: ${lost(state)}`);
      const ids = [...new Set(writes.map((w) => w.body.mutation))];
      needs(MUTATION_ID, ids.length === 1, `the attempts carried ${ids.length} mutation ids: ${JSON.stringify(ids)}`);
      const held = (await host.all("messages")).rows;
      needs(MUTATION_ID, held.length === 1 && held[0].id === ids[0], `the host holds ${held.length} rows for one write`);
      needs(MUTATION_ID, state === "sent", `the page ended the write in state ${state}`);
      return `${writes.length} attempts all carried ${ids[0]}, and the host holds one row`;
    },
  },
  {
    name: "A lost answer",
    async run({ host, profile }) {
      const tab = await profile.tab(`${host.origin}/`);
      await host.control({ drop_answers: 1 });
      const state = await tab.post("A made-up message whose answer never arrives.", SETTLED);
      // The network drops, then returns; the page may send again before or after.
      await tab.offline();
      await tab.online();
      await tab.until(`document.body.dataset.state === "caught-up"`, "the page to catch up");
      const writes = (await tab.sentWrites()).filter((w) => w.body.collection === "messages");
      needs(AT_MOST_ONCE, writes.length >= 2, `the page never sent the write again after its answer was lost (${writes.length} attempt): ${lost(state)}`);
      const ids = [...new Set(writes.map((w) => w.body.mutation))];
      needs(AT_MOST_ONCE, ids.length === 1, `the attempts carried ${ids.length} mutation ids: ${JSON.stringify(ids)}`);
      const last = writes.at(-1).answer;
      needs(AT_MOST_ONCE, last?.ok === true && last.applied === false, `the host's answer to the repeat: ${JSON.stringify(last)}`);
      const held = (await host.all("messages")).rows;
      needs(AT_MOST_ONCE, held.length === 1, `the host holds ${held.length} rows for one write`);
      const emptied = await within(tab, showsUnsent(0));
      needs(AT_MOST_ONCE, emptied && (await shown(tab, "host")).includes(ids[0]), "the page kept the write in its outbox after the host confirmed it");
      return `the repeat of ${ids[0]} was answered as already applied, and the page emptied its outbox`;
    },
  },
  {
    name: "Reload while offline",
    async run({ host, profile, site }) {
      const tab = await profile.tab(`${host.origin}/`);
      await tab.offline();
      const states = [];
      states.push(await tab.post("The first made-up message written offline.", SETTLED));
      states.push(await tab.post("The second made-up message written offline.", SETTLED));
      const ids = await keptOffline(tab, SURVIVES_RELOAD, states);
      await tab.close();

      // The reader reopens the page with the network still off.
      const reopened = await profile.tab(`${host.origin}/`, { offlineFrom: site });
      await within(reopened, showsUnsent(2));
      const again = await shown(reopened, "outbox");
      needs(SURVIVES_RELOAD, JSON.stringify(again) === JSON.stringify(ids), `after the reopen the page shows ${JSON.stringify(again)} as not yet sent, not ${JSON.stringify(ids)}`);

      await reopened.online();
      await reopened.until(`document.body.dataset.state === "caught-up"`, "the page to catch up");
      const held = (await host.all("messages")).rows.map((r) => r.id);
      needs(SURVIVES_RELOAD, JSON.stringify(held) === JSON.stringify(ids), `the host holds ${JSON.stringify(held)}, not ${JSON.stringify(ids)} in the order written`);
      needs(SURVIVES_RELOAD, await within(reopened, showsUnsent(0)), "the page still shows a message as not yet sent after the host confirmed it");
      return "both messages showed as not yet sent after the reopen, and reached the host in the order written";
    },
  },
  {
    name: "Two tabs reconnect together",
    async run({ host, profile }) {
      const first = await profile.tab(`${host.origin}/`);
      const second = await profile.tab(`${host.origin}/`);
      await first.offline();
      await second.offline();
      const a = await first.post("A made-up message written offline in the first tab.", SETTLED);
      const b = await second.post("A made-up message written offline in the second tab.", SETTLED);
      needs(ONE_SENDER, a === "unsent" && b === "unsent", `the tabs did not keep their messages: ${lost(a === "unsent" ? b : a)}`);
      const both = (await within(first, showsUnsent(2))) && (await within(second, showsUnsent(2)));
      const held1 = (await shown(first, "outbox")).sort();
      const held2 = (await shown(second, "outbox")).sort();
      needs(ONE_SENDER, both && JSON.stringify(held1) === JSON.stringify(held2), `the tabs hold different outboxes: ${JSON.stringify(held1)} and ${JSON.stringify(held2)}`);

      await Promise.all([first.online(), second.online()]);
      await first.until(`document.body.dataset.state === "caught-up"`, "the first tab to catch up");
      await second.until(`document.body.dataset.state === "caught-up"`, "the second tab to catch up");
      const sent = byMutation([...(await first.sentWrites()), ...(await second.sentWrites())]);
      for (const id of held1) {
        const n = sent.get(id)?.length || 0;
        needs(ONE_SENDER, n === 1, `the tabs sent ${id} ${n} times`);
      }
      const onHost = (await host.all("messages")).rows.map((r) => r.id).sort();
      needs(ONE_SENDER, JSON.stringify(onHost) === JSON.stringify(held1), `the host holds ${JSON.stringify(onHost)}`);
      for (const tab of [first, second]) {
        const done = await within(tab, `${showsUnsent(0)} && ${JSON.stringify(held1)}.every((id) => document.querySelector('#messages li[data-from="host"][data-id="' + id + '"]'))`);
        needs(ONE_SENDER, done, "a tab does not show both messages as sent");
      }
      return "each write reached the host once, and both tabs show both as sent";
    },
  },
  {
    name: "A write that never reached the host",
    hostArgs: (dir) => ["--rows", join(dir, "rows")],
    async run({ host, profile, dir }) {
      const git = gitSite(dir);
      const rows = join(dir, "rows");
      mkdirSync(rows, { recursive: true });
      writeFileSync(join(rows, "messages.jsonl"), "");
      const gitFile = join(git.site, "data/messages.jsonl");
      const count = () => lines(gitFile).length;
      const start = count();

      const tab = await profile.tab(`${host.origin}/`);
      await tab.offline();
      const state = await tab.post("A made-up message still in the outbox at pull time.", SETTLED);
      const [id] = await keptOffline(tab, ONLY_THROUGH_HOST, [state]);

      let out = pullThroughFakeAdapter(dir, git, rows, "messages");
      needs(ONLY_THROUGH_HOST, count() === start, `a pull while the write was unsent changed git:\n${out}`);

      await tab.online();
      await tab.until(`document.body.dataset.state === "caught-up"`, "the page to catch up");
      const held = (await host.all("messages")).rows.map((r) => r.id);
      needs(ONLY_THROUGH_HOST, JSON.stringify(held) === JSON.stringify([id]), `the host holds ${JSON.stringify(held)} after delivery`);
      out = pullThroughFakeAdapter(dir, git, rows, "messages");
      needs(ONLY_THROUGH_HOST, count() === start + 1, `the pull after delivery added ${count() - start} rows to git:\n${out}`);
      out = pullThroughFakeAdapter(dir, git, rows, "messages");
      needs(ONLY_THROUGH_HOST, count() === start + 1, `a second pull added ${count() - start - 1} more rows:\n${out}`);
      return "the pull before delivery left git alone, and the pull after it added the message once";
    },
  },
];

/** Each case expected to fail, and the requirement it must fail on. */
function expectedFailures() {
  const file = join(here, "expected-failures.json");
  const listed = JSON.parse(readFileSync(file, "utf8"));
  const names = new Set(CASES.map((c) => c.name));
  for (const name of Object.keys(listed)) if (!names.has(name)) fail(`${file} lists "${name}", which is not a case in outbox.mjs`);
  return listed;
}

async function main() {
  const expected = expectedFailures();
  const top = scratch("browser-outbox");
  let browser;
  let failed = 0;
  try {
    browser = await Browser.start(top);
    console.log(`browser ${browser.product}`);
    for (const c of CASES) {
      const dir = join(top, CASES.indexOf(c).toString());
      mkdirSync(dir);
      const site = copySite(join(dir, "site"));
      const host = await Host.start(site, c.hostArgs ? c.hostArgs(dir) : []);
      const profile = await browser.profile();
      const want = expected[c.name];
      try {
        let said;
        let err;
        try {
          said = await c.run({ host, profile, dir, site });
        } catch (e) {
          err = e;
        }
        if (!want && err) throw new Error(why(err));
        if (!want) console.log(`ok    ${c.name}: ${said}`);
        else if (err instanceof RuleMissing && err.requirement === want) console.log(`xfail ${c.name}: ${why(err)}`);
        else if (err) throw new Error(`expected to fail on "${want}", it failed for another reason: ${why(err)}`);
        else throw new Error(`it passes now (${said}); delete its entry from tests/browser/expected-failures.json`);
      } catch (e) {
        failed++;
        console.error(`FAIL  ${c.name}: ${e.message}`);
      } finally {
        await profile.close().catch(() => {});
        await host.stop();
      }
    }
  } finally {
    await browser?.stop();
    removeScratch(top);
  }
  if (failed) fail(`${failed} of ${CASES.length} cases failed`);
  console.log("browser outbox: ok");
}

main().catch((e) => {
  console.error(`browser outbox: ${e.message}`);
  process.exit(1);
});
