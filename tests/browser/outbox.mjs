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
// today. xfail.mjs runs them and holds each to expected-failures.json:
// every listed case must fail on the requirement its entry names, and every
// other case must pass. Task 4.2 makes a case required by deleting its
// entry. driver.mjs says how the run stays on this machine. Every account
// and message is made up.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gitSite, lines, pullThroughFakeAdapter } from "./driver.mjs";
import { SETTLED, keptOffline, lost, needs, runCases, shown, showsUnsent, within } from "./xfail.mjs";

const MUTATION_ID = "Every write carries a mutation id chosen once";
const AT_MOST_ONCE = "A host applies each mutation id at most once";
const SURVIVES_RELOAD = "The outbox survives a reload";
const ONE_SENDER = "One sender per account and device";
const ONLY_THROUGH_HOST = "An offline write reaches git only through its host";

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

runCases("browser outbox", "outbox.mjs", CASES).catch((e) => {
  console.error(`browser outbox: ${e.message}`);
  process.exit(1);
});
