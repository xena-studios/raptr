// Waiting for a page at rest, not for the network or the clock: what the accessibility
// checks measure has to be what people see once it has settled.
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";

const HEAD = fileURLToPath(new URL("./fixtures/head.png", import.meta.url));

/** Player heads come from mc-heads.net in the app; here, from a local image, so no
 *  outside server decides when a page has loaded. */
export async function localImages(page: Page) {
  await page.route(/^https:\/\/mc-heads\.net\//, (route) =>
    route.fulfill({ path: HEAD, contentType: "image/png" }),
  );
}

/**
 * Until the page is at rest: nothing loading (no `aria-busy`), the fonts in, every image
 * on screen decoded, no animation or transition running (a colour mid-transition has a
 * contrast of its own), and no "done" notification still up (it fades out on its own
 * after a few seconds, which could be in the middle of a check). It has to hold for a
 * few checks in a row, so a gap between one load and the next doesn't count.
 */
export async function settled(page: Page) {
  await page.evaluate(() => {
    (globalThis as { __raptrCalm?: number }).__raptrCalm = 0;
  });
  await page.waitForFunction(
    () => {
      const w = globalThis as { __raptrCalm?: number };
      const onScreen = (el: Element) => {
        const r = el.getBoundingClientRect();
        return r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;
      };
      const calm =
        !document.querySelector('[aria-busy="true"], [data-type="success"]') &&
        document.fonts.status === "loaded" &&
        [...document.images].every((img) => img.complete || !onScreen(img)) &&
        document.getAnimations().every((a) => a.playState !== "running");
      w.__raptrCalm = calm ? (w.__raptrCalm ?? 0) + 1 : 0;
      return w.__raptrCalm >= 3;
    },
    undefined,
    { polling: 100 },
  );
}
