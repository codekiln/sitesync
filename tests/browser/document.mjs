// The conformance case "Two devices append to one reader document" against
// sitesync-fake-sync-host's whole-document stand-in, `--writes document`:
// a synthetic host that saves a reader's rows only by replacing the
// reader's whole document, with no atomic append and no conditional write,
// as docs/adapters.md describes a Claude artifact's database. It models
// that documented save only; it shows nothing about a real host.
//
//   node tests/browser/document.mjs
//
// `mise run browser:document` builds the binaries first. On this stand-in
// the case must fail on the requirement expected-failures.json names: each
// device reads back its own message, and the host keeps only the second.
// The same case passes in contract.mjs against hosts that add an `append`
// row by itself. Every account and message is made up.
import * as twoDevicesAppend from "./append-case.mjs";
import { needs, runCases } from "./xfail.mjs";

const CASES = [
  {
    name: twoDevicesAppend.NAME,
    hostArgs: () => ["--writes", "document"],
    run: (ctx) =>
      twoDevicesAppend.run({ ...ctx, writes: "document", check: (ok, msg) => needs(twoDevicesAppend.REQUIREMENT, ok, msg) }),
  },
];

runCases("browser document", "document.mjs", CASES).catch((e) => {
  console.error(`browser document: ${e.message}`);
  process.exit(1);
});
