// The browser smoke test: a synthetic page in headless Chrome against
// sitesync-fake-sync-host on localhost.
//
//   node tests/browser/smoke.mjs
//
// `mise run browser:smoke` builds the host first. driver.mjs says how the
// driver finds Chrome and the host, and keeps the run on this machine. The
// page and its rows are made up.
import { Browser, Host, copySite, fail, removeScratch, scratch } from "./driver.mjs";
import { join } from "node:path";

async function main() {
  const dir = scratch("browser-smoke");
  let host;
  let browser;
  try {
    const site = copySite(join(dir, "site"));
    host = await Host.start(site);
    browser = await Browser.start(dir);
    console.log(`browser ${browser.product}`);

    // 1. The page opens against the fake host and reads git's made-up rows.
    const page = await browser.defaultProfile().tab(`${host.origin}/`);
    const channels = await page.eval(`[...document.querySelectorAll("#channels li")].map((l) => l.dataset.id)`);
    if (JSON.stringify(channels) !== JSON.stringify(["git:lobby", "git:sandbox"])) fail(`channels from git: ${channels}`);
    const gitMessages = await page.eval(`document.querySelectorAll('#messages li[data-from="git"]').length`);
    if (gitMessages !== 1) fail(`messages from git: ${gitMessages}`);
    console.log("ok  the page opened on localhost and read 2 channels and 1 message from git");

    // 2. A reader writes a made-up message.
    const text = "A made-up message from the browser smoke test.";
    await page.post(text);
    await page.until(`document.querySelectorAll('#messages li[data-from="host"]').length === 1`, "the message to show");
    const [sent] = await page.sentWrites();
    if (page.writes.length !== 1 || sent.body.fields?.text !== text || sent.answer?.ok !== true) fail(`the write the driver saw: ${JSON.stringify(page.writes)}`);

    // 3. The reader changes a channel setting, a state row.
    await page.setNotify("mentions");
    await page.until(`document.body.dataset.state === "saved"`, "the setting to be saved");

    // The host holds each row once, with the writer from the header.
    const msgs = (await host.all("messages")).rows;
    if (msgs.length !== 1 || msgs[0].fields.text !== text || msgs[0].fields.channel !== "git:lobby" || msgs[0].author.id !== "reader-fake-1") {
      fail(`the host's messages: ${JSON.stringify(msgs)}`);
    }
    const sets = (await host.all("settings")).rows;
    if (sets.length !== 1 || sets[0].fields.notify !== "mentions" || sets[0].version !== 1) fail(`the host's settings: ${JSON.stringify(sets)}`);
    console.log("ok  the page wrote one message and one channel setting, and the host holds each once");

    // 4. After a reload the page shows both rows again.
    await page.reload();
    const shown = await page.eval(`document.querySelector('#messages li[data-from="host"]')?.textContent`);
    if (shown !== `git:lobby ${text}`) fail(`the message after reload: ${shown}`);
    const notify = await page.eval(`document.getElementById("notify").value`);
    if (notify !== "mentions") fail(`the setting after reload: ${notify}`);
    console.log("ok  after a reload the page showed the message and the setting again");

    // 5. The page opens with the network off, its files answered by its
    // app shell service worker, shows what it saved, and catches up when
    // the network returns.
    await page.shellHeld();
    const away = await browser.defaultProfile().tab(`${host.origin}/`, { offline: true });
    if (await away.eval(`navigator.onLine`)) fail("the tab opened online");
    const kept = await away.eval(`document.querySelector('#messages li[data-from="host"]')?.textContent`);
    if (kept !== `git:lobby ${text}`) fail(`the message after opening offline: ${kept}`);
    const later = "A made-up message written offline.";
    const state = await away.post(later, ["sent", "unsent"]);
    if (state !== "unsent" || away.writes.length !== 0) fail(`a write with the network off ended ${state}: ${JSON.stringify(away.writes)}`);
    await away.online();
    await away.until(`document.body.dataset.state === "caught-up"`, "the page to catch up");
    const after = (await host.all("messages")).rows;
    if (after.length !== 2 || after[1].fields.text !== later) fail(`the host's messages after the network returned: ${JSON.stringify(after)}`);
    console.log("ok  the page opened offline from what it saved, kept a message written offline, and sent it when the network returned");

    // 6. Two changes to one setting while offline: the second was made
    // against the version the first replaces, and must not be refused as a
    // conflict with the reader's own change.
    const lobby = async () => (await host.all("settings")).rows.find((r) => r.id === "settings-git-lobby");
    const v1 = (await lobby()).version;
    await away.offline();
    for (const value of ["none", "all"]) {
      await away.setNotify(value);
      await away.until(`document.body.dataset.state === "unsent"`, `the setting ${value} to wait for the network`);
    }
    await away.online();
    await away.until(`["saved", "conflict"].includes(document.body.dataset.state)`, "the two changes to be sent");
    const twice = await lobby();
    if ((await away.state()) !== "saved" || twice.fields.notify !== "all" || twice.version !== v1 + 2) {
      fail(`two offline changes to one setting ended ${await away.state()}, with the host holding ${JSON.stringify(twice)}`);
    }
    console.log("ok  two changes to one setting made offline both reached the host, the second against the first's version");

    // 7. A conflict the reader settles by taking the host's value: nothing
    // more is sent, and the page shows the host's value.
    await away.offline();
    await away.setNotify("mentions");
    await away.until(`document.body.dataset.state === "unsent"`, "the setting to wait for the network");
    await host.control({ change: { collection: "settings", id: "settings-git-lobby", fields: { channel: "git:lobby", notify: "none" } } });
    const other = await lobby();
    await away.online();
    await away.until(`document.body.dataset.state === "conflict"`, "the host to refuse the change");
    await away.eval(`document.querySelector('#conflict button[data-choose="discard"]').click()`);
    await away.until(`document.body.dataset.state === "saved"`, "the reader's version to be discarded");
    const left = await away.eval(`({ box: document.getElementById("conflict").childElementCount, notify: document.getElementById("notify").value })`);
    const kept2 = await lobby();
    if (left.box !== 0 || left.notify !== "none" || kept2.version !== other.version || kept2.fields.notify !== "none") {
      fail(`after discarding, the page shows ${JSON.stringify(left)} and the host holds ${JSON.stringify(kept2)}`);
    }
    console.log("ok  discarding a refused setting sent nothing more and showed the host's value");

    // 8. Signing out with an unsent message, choosing to send it: offline the
    // page keeps the offer open, and online it sends the message, deletes
    // the account's database, and the account's other tab signs out too.
    await away.offline();
    const last = "A made-up message sent at sign-out.";
    if ((await away.post(last, ["sent", "unsent"])) !== "unsent") fail("the message before sign-out was not kept to send later");
    await away.eval(`document.getElementById("signout").click()`);
    await away.until(`document.body.dataset.state === "sign-out-offer"`, "the page to offer to send or save the unsent message");
    await away.eval(`document.querySelector('#unsent-offer button[data-offer="send"]').click()`);
    await away.until(`document.body.dataset.state === "sign-out-offer"`, "the page to say the message could not be sent offline");
    const offline = await away.eval(`(async () => (await indexedDB.databases()).filter((d) => d.name.startsWith("sitesync:smoke:")).length)()`);
    if (offline !== 1) fail(`sending at sign-out while offline left ${offline} databases; the account's must stay until its writes are sent`);
    await away.online();
    await away.eval(`document.querySelector('#unsent-offer button[data-offer="send"]').click()`);
    await away.until(`document.body.dataset.state === "signed-out"`, "the page to send the message and sign out");
    const sentLast = (await host.all("messages")).rows.filter((r) => r.fields.text === last);
    if (sentLast.length !== 1) fail(`the host holds ${sentLast.length} copies of the message sent at sign-out`);
    const dbs = await away.eval(`(async () => (await indexedDB.databases()).map((d) => d.name).filter((n) => n.startsWith("sitesync:smoke:")))()`);
    if (dbs.length !== 0) fail(`after sign-out the browser still holds ${JSON.stringify(dbs)}`);
    await page.until(`document.body.dataset.state === "signed-out"`, "the account's other tab to sign out");
    console.log("ok  signing out sent the unsent message once online, deleted the account's database, and signed out its other tab");

    console.log("browser smoke: ok");
  } finally {
    // Wait for each program to exit, so Chrome has stopped writing its profile.
    await browser?.stop();
    await host?.stop();
    removeScratch(dir);
  }
}

main().catch((e) => {
  console.error(`browser smoke: ${e.message}`);
  process.exit(1);
});
