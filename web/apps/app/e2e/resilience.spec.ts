// The app keeps going when things go wrong: opened offline, code a deploy removed, the
// phone's drawer as a modal, a Cloud session that ended, and addresses that lead nowhere.
import { expect, type Page, test } from "@playwright/test";

function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  return errors;
}

/** The browser says it's offline from the first moment (`navigator.onLine`), and the
 *  made-up Cloud can't be reached, as fetch couldn't. `goOnline` brings it back. */
async function startOffline(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __offline: boolean };
    w.__offline = true;
    Object.defineProperty(Navigator.prototype, "onLine", {
      configurable: true,
      get: () => !w.__offline,
    });
  });
}

async function setOnline(page: Page, online: boolean) {
  await page.evaluate((on) => {
    (window as unknown as { __offline: boolean }).__offline = !on;
    window.dispatchEvent(new Event(on ? "online" : "offline"));
  }, online);
}

test.describe("offline", () => {
  test("the web app opened offline says so, and signs in once it's back", async ({ page }) => {
    await startOffline(page);
    await page.goto("/?web#/");
    await expect(page.getByRole("heading", { name: "You're offline" })).toBeVisible();
    // Not a placeholder waiting forever.
    await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
    await setOnline(page, true);
    await expect(page.getByRole("heading", { name: "Sign in to Raptr Cloud" })).toBeVisible();
  });

  test("losing the connection with the app open shows a strip over it", async ({ page }) => {
    await page.goto("/?web&cloud#/");
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    await setOnline(page, false);
    const strip = page.getByRole("status").filter({ hasText: "You're offline." });
    await expect(strip).toBeVisible();
    // The screen stays.
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    await setOnline(page, true);
    await expect(strip).toHaveCount(0);
  });
});

test.describe("code a deploy removed", () => {
  // A screen's code: as the dev server serves it, or its chunk in the e2e build.
  const code = (route: string) =>
    new RegExp(`/src/routes/${route}\\.tsx|/assets/routes/${route}-[\\w-]+\\.js$`);
  const newScreen = code("new");

  test("a screen whose code can't be fetched offers a reload, which recovers", async ({ page }) => {
    await page.route(newScreen, (route) => route.abort());
    await page.goto("/#/new");
    // One automatic reload, then (still missing) the way out: not a dead end.
    await expect(page.getByRole("heading", { name: "Raptr needs to reload" })).toBeVisible();
    await expect(page.getByRole("navigation", { name: "Servers" })).toBeVisible();
    await page.unroute(newScreen);
    await page.getByRole("button", { name: "Reload" }).click();
    await expect(
      page.getByRole("main").getByRole("heading", { name: "New server" }).first(),
    ).toBeVisible();
  });

  test("Settings whose code can't be fetched break only the popup", async ({ page }) => {
    const settingsCode = code("settings");
    await page.route(settingsCode, (route) => route.abort());
    // Reloaded for it a moment ago already (lib/pwa.ts), so no reload now: in a build the
    // settings' code is fetched ahead when the app is idle, and its failure would reload
    // the page at that moment, before or after the click.
    await page.addInitScript(() =>
      sessionStorage.setItem("raptr.reloadedForCode", `${Date.now()}`),
    );
    await page.goto("/#/");
    const nav = page.getByRole("navigation", { name: "Servers" });
    await expect(nav.getByText("Survival SMP")).toBeVisible();
    await nav.getByRole("button", { name: "Settings", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "Settings" });
    await expect(dialog.getByRole("heading", { name: "Raptr needs to reload" })).toBeVisible();
    // Closing it leaves a working window.
    await dialog.getByRole("button", { name: "Close the settings" }).click();
    await expect(dialog).toHaveCount(0);
    await nav.getByText("Survival SMP").click();
    await expect(
      page.getByRole("main").getByRole("heading", { level: 1, name: "Survival SMP" }),
    ).toBeVisible();
  });
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  test("the drawer is modal: the screen behind is inert, Esc closes it", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/?web&cloud#/");
    const main = page.getByRole("main");
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toBeVisible();
    const toggle = page.getByRole("button", { name: "Show the sidebar" });
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    await toggle.click();
    const hide = page.getByRole("button", { name: "Hide the sidebar" });
    await expect(hide).toHaveAttribute("aria-expanded", "true");
    const drawer = page.getByRole("dialog", { name: "Sidebar" });
    await expect(drawer.getByRole("navigation", { name: "Servers" })).toBeVisible();
    await expect(page.locator("main")).toHaveAttribute("inert", "");
    // The web app links to its source code (AGPL-3.0, section 13).
    await expect(drawer.getByRole("link", { name: "Source code" })).toHaveAttribute(
      "href",
      "https://github.com/xena-studios/raptr",
    );
    await page.keyboard.press("Escape");
    await expect(drawer.getByRole("navigation", { name: "Servers" })).toHaveCount(0);
    await expect(page.locator("main")).not.toHaveAttribute("inert");
    await expect(toggle).toBeFocused();
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(errors).toEqual([]);
  });
});

test.describe("the web app", () => {
  test("a session that ended asks to sign in again, not reconnecting forever", async ({ page }) => {
    await page.goto("/?web&cloud#/");
    await page
      .getByRole("listitem")
      .filter({ hasText: "friends-box" })
      .getByRole("link", { name: /Friends SMP/ })
      .click();
    await expect(
      page.getByRole("main").getByRole("heading", { level: 1, name: "Friends SMP" }),
    ).toBeVisible();
    const at = page.url();
    // Cloud forgets this browser's session, and the machine's connection drops.
    await page.evaluate(() => {
      const cloud = (
        globalThis as unknown as {
          __raptrCloud: {
            signedIn: boolean;
            sockets: Set<{ kill(code: number, reason: string): void }>;
          };
        }
      ).__raptrCloud;
      cloud.signedIn = false;
      for (const s of [...cloud.sockets]) s.kill(4014, "access_changed");
    });
    await expect(page.getByRole("heading", { name: "Sign in to Raptr Cloud" })).toBeVisible();
    await expect(page.getByText("Reconnecting…")).toHaveCount(0);
    // Signing in again goes back to where it was.
    expect(page.url()).toBe(at);
    await page.getByRole("button", { name: "Sign in with a passkey" }).click();
    await expect(
      page.getByRole("main").getByRole("heading", { level: 1, name: "Friends SMP" }),
    ).toBeVisible();
  });

  test("this computer's screens go home: the web app has no engine of its own", async ({
    page,
  }) => {
    await page.goto("/servers/smp/console?web&cloud");
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    await expect(page).toHaveURL(/\/\?web&cloud$|\/$/);
    await page.goto("/databases?web&cloud");
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
  });

  test("signed out, any screen is the sign-in screen", async ({ page }) => {
    await page.goto("/m/mch_fakefriendsbox/servers/friends/console?web");
    await expect(page.getByRole("heading", { name: "Sign in to Raptr Cloud" })).toBeVisible();
    await expect(page.getByRole("link", { name: "Source code" }).first()).toBeVisible();
  });

  test("the browser keeps its zoom and tab shortcuts", async ({ page }) => {
    await page.goto("/?web&cloud#/");
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    const taken = await page.evaluate(() =>
      ["=", "-", "0", "1", "9"].map((key) => {
        const e = new KeyboardEvent("keydown", { key, ctrlKey: true, cancelable: true });
        window.dispatchEvent(e);
        return e.defaultPrevented;
      }),
    );
    expect(taken).toEqual([false, false, false, false, false]);
  });
});

test("a server, database or host that isn't there shows Nothing here", async ({ page }) => {
  await page.goto("/#/servers/no-such-server/console");
  await expect(page.getByRole("heading", { name: "Nothing here" })).toBeVisible();
  // The sidebar stays, to go somewhere else.
  await expect(page.getByRole("navigation", { name: "Servers" })).toBeVisible();
  await expect(page.getByText("list_servers")).toHaveCount(0);
  await page.goto("/#/databases/no-such-host");
  await expect(page.getByRole("heading", { name: "Nothing here" })).toBeVisible();
});
