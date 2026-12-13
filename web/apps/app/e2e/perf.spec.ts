// The console under a flood (10,000 lines a second for 3 seconds): the window keeps
// drawing and answering. Budgets from docs/decisions/0007-stack.md.
import { expect, test } from "@playwright/test";

test("a console flood keeps the window responsive", async ({ page, browserName }, info) => {
  await page.goto("/#/servers/smp/console");
  await page.locator(".xterm").waitFor();
  await page.waitForTimeout(1000);
  const gaps = await page.evaluate(async () => {
    const fake = (
      window as unknown as { __raptrFake: { flood: (id: string, n: number, s: number) => void } }
    ).__raptrFake;
    fake.flood("smp", 10_000, 3);
    const gaps: number[] = [];
    let last = performance.now();
    await new Promise<void>((done) => {
      const end = last + 3500;
      const frame = (now: number) => {
        gaps.push(now - last);
        last = now;
        if (now < end) requestAnimationFrame(frame);
        else done();
      };
      requestAnimationFrame(frame);
    });
    return gaps;
  });
  gaps.sort((a, b) => a - b);
  const p95 = gaps[Math.floor(gaps.length * 0.95)] ?? 0;
  const worst = gaps.at(-1) ?? 0;
  info.annotations.push({
    type: "frames",
    description: `${gaps.length} frames, p95 ${p95.toFixed(1)} ms, worst ${worst.toFixed(1)} ms`,
  });
  console.log(
    `[${info.project.name}] ${gaps.length} frames in 3.5 s, p95 ${p95.toFixed(1)} ms, worst ${worst.toFixed(1)} ms`,
  );
  // Still drawing at least ~20 frames a second, and never stuck for half a second.
  // Frames come at 60 Hz, so gaps are 16.7 ms steps: 20 a second is a 50 ms gap (give
  // or take a little timer jitter), which headless Chromium lands on now and then.
  // WebKit on Linux CI draws without a GPU (p95 around 68 ms there, 33 ms on a Mac);
  // the app's WebKit on a Mac has one, so CI gets more room.
  const budget = browserName === "webkit" && process.env.CI ? 80 : 51;
  expect(p95).toBeLessThan(budget);
  expect(worst).toBeLessThan(500);
  // And it still answers: switching tabs works right after.
  await page.getByRole("link", { name: "Files" }).click();
  await expect(page.getByRole("grid").getByText("server.properties", { exact: true })).toBeVisible({
    timeout: 2000,
  });
});
