// The case "Two devices append to one reader document", from the scenario
// of that name in openspec/changes/add-concurrent-append-case/specs/
// offline-sync/spec.md. Two runners use it: contract.mjs, against hosts
// that add an `append` row by itself, and document.mjs, against the fake
// host's whole-document stand-in, where it is a known limit.
//
// Two devices of one made-up reader, each a browser profile of its own,
// both read the reader's messages before either writes. The laptop appends
// one message and reads back; then the phone appends one and reads back.
// Each device must see its own message, and the host must hold both.
//
// Only how a device writes depends on the host, as it would on a real page:
//
// - `rows`: one write with its mutation id, which the host adds by itself.
// - `document`: the rows the device read plus its own, sent as the reader's
//   whole document, which the host takes whatever it held by then.
//
// Reading back its own message is not enough: on a whole-document host
// both devices see their own message and the host keeps only the phone's.

export const NAME = "Two devices append to one reader document";
export const REQUIREMENT = "A confirmed append row survives another device's write";

const READER = "reader-fake-1";

/** Send one of the reader's requests from the tab, and return its status and JSON answer. */
function request(tab, method, path, body) {
  return tab.eval(`fetch(${JSON.stringify(path)}, {
    method: ${JSON.stringify(method)},
    headers: { "content-type": "application/json", "x-fake-author": ${JSON.stringify(READER)} },
    ${body === undefined ? "" : `body: ${JSON.stringify(JSON.stringify(body))},`}
  }).then(async (r) => ({ status: r.status, answer: await r.json() }))`);
}

/** The reader's messages as one device reads them. */
async function read(tab, writes) {
  const path = writes === "document" ? "/api/document?collection=messages" : "/api/changes?collection=messages&limit=1000";
  const { status, answer } = await request(tab, "GET", path);
  if (status !== 200 || !answer.ok) throw new Error(`a read answered ${status}: ${JSON.stringify(answer)}`);
  const rows = writes === "document" ? answer.rows : answer.rows.filter((r) => r.author.id === READER);
  return rows.map((r) => ({ id: r.id, at: r.at, fields: r.fields }));
}

/** Append `row` from one device, which read `snapshot` before. */
async function append(tab, writes, snapshot, row) {
  const sent =
    writes === "document"
      ? await request(tab, "PUT", "/api/document?collection=messages", { rows: [...snapshot, row] })
      : await request(tab, "POST", "/api/write", { collection: "messages", kind: "append", mutation: row.id, at: row.at, fields: row.fields });
  if (sent.status !== 200 || !sent.answer.ok) throw new Error(`the host did not confirm ${row.id}: ${JSON.stringify(sent)}`);
}

/**
 * Run the case. `check(ok, msg)` throws the runner's own failure for this
 * case's rule when `ok` is false; any other failure is a plain Error.
 */
export async function run({ host, profile, browser, writes, check }) {
  const second = await browser.profile();
  try {
    const laptop = await profile.tab(`${host.origin}/`);
    const phone = await second.tab(`${host.origin}/`);
    const a = { id: "m-fake-laptop-1", at: "2026-12-30T09:00:00Z", fields: { text: "A made-up message from the laptop." } };
    const b = { id: "m-fake-phone-1", at: "2026-12-30T09:00:01Z", fields: { text: "A made-up message from the phone." } };

    // Both devices read the reader's messages before either writes.
    const seenByLaptop = await read(laptop, writes);
    const seenByPhone = await read(phone, writes);
    if (seenByLaptop.length || seenByPhone.length) throw new Error("the reader's messages are not empty at the start");

    await append(laptop, writes, seenByLaptop, a);
    const laptopBack = (await read(laptop, writes)).map((r) => r.id);
    if (!laptopBack.includes(a.id)) throw new Error(`the laptop reads back ${JSON.stringify(laptopBack)}, without its own message`);

    await append(phone, writes, seenByPhone, b);
    const phoneBack = (await read(phone, writes)).map((r) => r.id);
    if (!phoneBack.includes(b.id)) throw new Error(`the phone reads back ${JSON.stringify(phoneBack)}, without its own message`);

    const held = (await host.all("messages")).rows.map((r) => r.id);
    check(
      held.includes(a.id) && held.includes(b.id),
      `each device read back its own message, but the host holds ${JSON.stringify(held)}, not both ${a.id} and ${b.id}`,
    );
    return `each device read back its own message, and the host holds both`;
  } finally {
    await second.close().catch(() => {});
  }
}
