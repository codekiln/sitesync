// Runs the synthetic offline API probe in a local Chrome and prints each frame's report.
//
// Serve this folder twice, so the frames are cross-site to the top page:
//   python3 -m http.server 8701 --bind 127.0.0.1 -d <this folder>
//   python3 -m http.server 8702 --bind 127.0.0.1 -d <this folder>
// Then: node run.cjs <path to a playwright-core package> [<path to a Chrome binary>]
//
// The probe writes one made-up value in IndexedDB at the top level of 127.0.0.1:8702,
// then opens index.html on localhost:8701, whose four frames try each storage API.
const { chromium } = require(process.argv[2]);
(async () => {
  const browser = await chromium.launch({
    executablePath: process.argv[3],
    headless: true,
    // Playwright turns off third-party storage partitioning by default; drop its feature list.
    ignoreDefaultArgs: ["--disable-features"],
  });
  const page = await (await browser.newContext()).newPage();
  await page.goto("http://127.0.0.1:8702/frame.html?mode=write&next=http://localhost:8701/index.html");
  await page.waitForURL("http://localhost:8701/index.html");
  await page.waitForFunction(
    () => (document.getElementById("out").textContent.match(/## /g) || []).length === 4,
    null,
    { timeout: 15000 },
  );
  console.log("browser " + browser.version());
  console.log(await page.evaluate(() => document.getElementById("out").textContent));
  await browser.close();
})().catch((e) => { console.error(e); process.exit(1); });
