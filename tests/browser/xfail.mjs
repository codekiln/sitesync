// The expected-failure runner the offline-sync cases share, for cases the
// browser module cannot pass yet and for known limits of a host model. It
// runs outbox.mjs and local.mjs, whose cases tasks 4.1 to 4.4b made
// required, and document.mjs, whose case is a known limit of a host that
// saves a reader's rows only as a whole document.
//
// Every check in a case names the spec requirement it checks.
// expected-failures.json lists, under each case file's name, each case that
// must fail today and the requirement it must fail on. A file's run passes
// when every listed case fails a check of that requirement and every other
// case passes. It fails when a listed case passes, which means its entry
// should go, when a listed case fails for any other reason, such as a
// timeout, a page error or a check of another requirement, and when the
// list names a case or a file that does not exist. The task that makes a
// case pass deletes its entry.
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { Browser, Host, copySite, fail, here, removeScratch, scratch } from "./driver.mjs";

/** A check of one spec requirement failed. */
export class RuleMissing extends Error {
  constructor(requirement, msg) {
    super(msg);
    this.requirement = requirement;
  }
}

/** Why a case failed, naming the requirement when a check of one failed. */
const why = (e) => (e instanceof RuleMissing ? `missing "${e.requirement}": ${e.message}` : e.message);

export function needs(requirement, ok, msg) {
  if (!ok) throw new RuleMissing(requirement, msg);
}

// The states a page ends a write in: confirmed, kept to send later, or lost.
export const SETTLED = ["sent", "unsent", "not-sent"];
// How long a page may take to share or send its outbox before a check fails.
const SETTLE_MS = 5_000;

/** The ids of the messages a tab shows from one source: "git", "host" or "outbox". */
export const shown = (tab, from) =>
  tab.eval(`[...document.querySelectorAll('#messages li[data-from="${from}"]')].map((l) => l.dataset.id)`);

/** True once `expression` holds in the tab, false if it does not within `ms`. */
export async function within(tab, expression, ms = SETTLE_MS) {
  const end = Date.now() + ms;
  for (;;) {
    if (tab.errors.length) fail(`the page reported an error: ${JSON.stringify(tab.errors)}`);
    if (await tab.eval(expression)) return true;
    if (Date.now() > end) return false;
    await new Promise((r) => setTimeout(r, 25));
  }
}

export const showsUnsent = (n) => `document.querySelectorAll('#messages li[data-from="outbox"]').length === ${n}`;

/** What a page did with a write it could not send, in words for a failure. */
export const lost = (state) =>
  state === "not-sent" ? "the send failed and the page kept nothing" : `the page ended the write in state ${state}`;

/** An id the adapters accept, as design.md D5 asks of a mutation id. */
const validId = (id) => typeof id === "string" && /^[A-Za-z0-9_-]{1,64}$/.test(id);

/** Check that `tab` kept `n` messages written offline, and return their ids in the order shown. */
export async function keptOffline(tab, requirement, states) {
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

/** The cases of `file` expected to fail, and the requirement each must fail on. */
function expectedFailures(file, cases) {
  const list = join(here, "expected-failures.json");
  const all = JSON.parse(readFileSync(list, "utf8"));
  for (const f of Object.keys(all)) if (!existsSync(join(here, f))) fail(`${list} lists ${f}, which is not a file in tests/browser`);
  const listed = all[file] || {};
  const names = new Set(cases.map((c) => c.name));
  for (const name of Object.keys(listed)) if (!names.has(name)) fail(`${list} lists "${name}", which is not a case in ${file}`);
  return listed;
}

/**
 * Run each case once, against a new fake host that keeps the contract and
 * a new browser profile, and hold it to expected-failures.json. A case may
 * give `hostArgs(dir)` and `site(dir)`, which makes the site folder the host
 * serves; by default it is a copy of the synthetic site.
 */
export async function runCases(label, file, cases) {
  const expected = expectedFailures(file, cases);
  const top = scratch(label.replace(/\W+/g, "-"));
  let browser;
  let failed = 0;
  try {
    browser = await Browser.start(top);
    console.log(`browser ${browser.product}`);
    for (const c of cases) {
      const dir = join(top, cases.indexOf(c).toString());
      mkdirSync(dir);
      const site = c.site ? c.site(dir) : copySite(join(dir, "site"));
      const host = await Host.start(site, c.hostArgs ? c.hostArgs(dir) : []);
      const profile = await browser.profile();
      const want = expected[c.name];
      try {
        let said;
        let err;
        try {
          said = await c.run({ host, profile, dir, site, browser });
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
  if (failed) fail(`${failed} of ${cases.length} cases failed`);
  console.log(`${label}: ok`);
}
