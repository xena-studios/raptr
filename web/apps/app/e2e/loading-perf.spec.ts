// How the app feels while it loads: how long the common clicks take to show their screen,
// whether a loading indicator shows on the way, and that code is fetched before it's
// needed (the editor's chunk before a file is opened). Timings are logged (and noted on
// the test) for comparison; the checks are about what someone sees, not about the
// machine's speed.
import { expect, type Page, test } from "@playwright/test";

/** Counts the frames in which a loading indicator could be seen. */
async function watchLoading(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __loadingFrames: number; __loadingLabels: string[] };
    w.__loadingFrames = 0;
    w.__loadingLabels = [];
    const visible = (el: Element) => {
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.height === 0) return false;
      for (let e: Element | null = el; e; e = e.parentElement)
        if (Number(getComputedStyle(e).opacity) < 0.1) return false;
      return true;
    };
    const frame = () => {
      const shown = [...document.querySelectorAll("[data-loading]")].filter(visible);
      if (shown.length) {
        w.__loadingFrames++;
        for (const el of shown) {
          const label = el.getAttribute("data-loading") || "loading";
          if (!w.__loadingLabels.includes(label)) w.__loadingLabels.push(label);
        }
      }
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
}

async function seen(page: Page) {
  return page.evaluate(() => {
    const w = window as unknown as { __loadingFrames: number; __loadingLabels: string[] };
    const out = { frames: w.__loadingFrames, labels: [...w.__loadingLabels] };
    w.__loadingFrames = 0;
    w.__loadingLabels = [];
    return out;
  });
}

/** Milliseconds from now until `done` resolves. */
async function timed(done: () => Promise<unknown>) {
  const start = Date.now();
  await done();
  return Date.now() - start;
}

function note(info: ReturnType<typeof test.info>, what: string, ms: number, extra = "") {
  info.annotations.push({ type: "timing", description: `${what}: ${ms} ms${extra}` });
  console.log(`[${info.project.name}] ${what}: ${ms} ms${extra}`);
}

test("the editor's code is fetched before a file is opened, and opens at once", async ({
  page,
}, info) => {
  await watchLoading(page);
  const editorCode: string[] = [];
  page.on("request", (r) => {
    if (/monaco/i.test(r.url())) editorCode.push(r.url());
  });
  await page.goto("/#/servers/smp/console");
  await page.locator(".xterm").waitFor();
  // Hovering the Files tab, then opening it: by the time a file can be clicked, the
  // editor's code is on its way.
  await page.getByRole("link", { name: "Files", exact: true }).hover();
  await page.getByRole("link", { name: "Files", exact: true }).click();
  const name = page.getByRole("grid").getByText("server.properties", { exact: true });
  await name.waitFor();
  await page.waitForTimeout(1500);
  expect
    .soft(editorCode.length, "the editor's chunk is requested before a file opens")
    .toBeGreaterThan(0);
  await seen(page);
  const ms = await timed(async () => {
    await name.click();
    await expect(page.locator(".monaco-editor .view-lines")).toHaveText(/\S/, { timeout: 15_000 });
  });
  const shown = await seen(page);
  note(info, "open a file → editor", ms, ` (loading shown ${shown.frames} frames)`);
  expect(shown.frames, "a preloaded editor opens without a loading state").toBe(0);
});

test("the settings open without a loading state once the app has settled", async ({
  page,
}, info) => {
  await watchLoading(page);
  await page.goto("/#/");
  const button = page.getByRole("button", { name: "Settings", exact: true });
  await button.waitFor();
  await page.waitForTimeout(1500);
  await seen(page);
  const ms = await timed(async () => {
    await button.click();
    await expect(
      page.getByRole("dialog", { name: "Settings" }).getByRole("navigation", { name: "Settings" }),
    ).toBeVisible();
  });
  const shown = await seen(page);
  note(info, "open the settings", ms, ` (loading shown ${shown.frames} frames)`);
  expect(shown.frames).toBe(0);
});

test("moving between a server's tabs, and back to ones already seen", async ({ page }, info) => {
  await watchLoading(page);
  await page.goto("/#/servers/smp/console");
  await page.locator(".xterm").waitFor();
  await page.waitForTimeout(1500);
  await seen(page);
  const tab = (label: string) => page.getByRole("link", { name: label, exact: true });
  const steps: [string, () => Promise<void>][] = [
    ["Files", () => page.getByRole("grid").getByText("server.properties").waitFor()],
    ["Backups", () => page.getByRole("heading", { name: "Backups" }).first().waitFor()],
    ["Console", () => page.locator(".xterm").waitFor()],
    ["Files", () => page.getByRole("grid").getByText("server.properties").waitFor()],
  ];
  const visited = new Set<string>();
  for (const [label, ready] of steps) {
    await tab(label).hover();
    await page.waitForTimeout(100);
    const ms = await timed(async () => {
      await tab(label).click();
      await ready();
    });
    const shown = await seen(page);
    const again = visited.has(label);
    note(
      info,
      `${again ? "back to" : "open"} the ${label} tab`,
      ms,
      ` (loading shown ${shown.frames} frames)`,
    );
    if (again) expect(shown.frames, `${label} again shows no loading state`).toBe(0);
    visited.add(label);
    await page.waitForTimeout(300);
  }
});

test("another server from the sidebar, and the new-server page", async ({ page }, info) => {
  await watchLoading(page);
  await page.goto("/#/servers/smp/console");
  await page.locator(".xterm").waitFor();
  await page.waitForTimeout(1500);
  await seen(page);
  const nav = page.getByRole("navigation", { name: "Servers" });
  const row = nav.getByRole("link", { name: /Vikings/ });
  await row.hover();
  await page.waitForTimeout(100);
  let ms = await timed(async () => {
    await row.click();
    await expect(page.getByRole("heading", { level: 1, name: "Vikings" })).toBeVisible();
  });
  let shown = await seen(page);
  note(info, "open another server", ms, ` (loading shown ${shown.frames} frames)`);
  expect(shown.frames).toBe(0);

  const add = page.getByRole("link", { name: /New server/ }).first();
  await add.hover();
  await page.waitForTimeout(100);
  ms = await timed(async () => {
    await add.click();
    await page.getByRole("main").getByRole("heading").first().waitFor();
  });
  shown = await seen(page);
  note(info, "open the new-server page", ms, ` (loading shown ${shown.frames} frames)`);
  expect(shown.frames).toBe(0);
});
