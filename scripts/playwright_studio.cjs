/*
 * Playwright acceptance check for Grid Studio.
 *
 * Usage:
 *   NODE_PATH=<path-to-playwright>/node_modules node scripts/playwright_studio.cjs <url>
 *
 * The check drives the same UI a person uses: solve, trip a line, run a
 * frequency study, economic dispatch, N-1 and load the five-bus scenario.
 */
const { chromium } = require("playwright");

const url = process.argv[2];
if (!url) {
  console.error("usage: playwright_studio.cjs <authenticated studio url>");
  process.exit(2);
}

(async () => {
  const browser = await chromium.launch({ headless: true });
  const page = await browser.newPage({ viewport: { width: 1500, height: 980 } });
  const errors = [];
  page.on("pageerror", (error) => errors.push("pageerror: " + error.message));
  page.on("console", (message) => {
    if (message.type() === "error") errors.push("console: " + message.text());
  });
  let failed = false;
  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: 20000 });
    await page.waitForSelector('.conn[data-state="live"]', { timeout: 15000 });
    await page.waitForFunction(() => {
      const value = document.querySelector("#kpi-load");
      return value && value.textContent !== "—";
    }, { timeout: 15000 });
    console.log("initial:", await page.textContent("#network-name"), "load", await page.textContent("#kpi-load"));

    // Select a line in the asset list and trip it.
    await page.locator("#line-list .asset-item", { hasText: "Mid-South" }).first().click();
    await page.waitForSelector("#inspector-content:not([hidden])");
    await page.getByRole("button", { name: "Trip breaker" }).click();
    await page.waitForFunction(() => {
      const items = Array.from(document.querySelectorAll("#line-list .asset-item"));
      return items.some((item) => item.textContent.includes("Mid-South") && item.dataset.open === "false");
    }, { timeout: 15000 });
    await page.getByRole("tab", { name: "Event log" }).click();
    await page.waitForFunction(() => document.body.innerText.includes("Operator opened line L1"), null, { timeout: 15000 });
    console.log("trip: line open and event recorded");

    // Frequency study.
    await page.getByRole("tab", { name: "Frequency", exact: true }).click();
    await page.fill("#freq-load-step", "20");
    await page.fill("#freq-duration", "10");
    await page.getByRole("button", { name: "Run study" }).click();
    await page.waitForFunction(() => {
      const summary = document.querySelector("#freq-summary");
      return summary && summary.textContent.includes("Nadir");
    }, { timeout: 20000 });
    console.log("frequency:", await page.textContent("#freq-summary"));

    // Dispatch.
    await page.getByRole("tab", { name: "Dispatch", exact: true }).click();
    await page.getByRole("button", { name: "Dispatch", exact: true }).click();
    await page.waitForFunction(() => document.querySelectorAll("#dispatch-body tr").length > 0, null, { timeout: 15000 });
    console.log("dispatch:", await page.textContent("#dispatch-summary"));

    // N-1.
    await page.getByRole("tab", { name: "N-1", exact: true }).click();
    await page.getByRole("button", { name: "Run N-1" }).click();
    await page.waitForFunction(() => document.querySelectorAll("#contingency-body tr").length > 0, null, { timeout: 30000 });
    console.log("n1:", await page.textContent("#contingency-summary"));

    // Five-bus scenario.
    await page.getByRole("tab", { name: "Scenario", exact: true }).click();
    await page.click("#scene-load-five");
    await page.waitForFunction(() => {
      const name = document.querySelector("#network-name");
      return name && name.textContent.includes("Five-bus");
    }, { timeout: 15000 });
    console.log("scenario:", await page.textContent("#network-name"));

    await page.screenshot({ path: "/tmp/grid-studio.png", fullPage: true });
    console.log("screenshot: /tmp/grid-studio.png");
  } catch (error) {
    failed = true;
    console.error("FAILED:", error.message);
  }
  if (errors.length) {
    failed = true;
    console.error("browser errors:\n" + errors.join("\n"));
  }
  await browser.close();
  if (failed) process.exit(1);
  console.log("PASS");
})().catch((error) => {
  console.error(error);
  process.exit(1);
});
