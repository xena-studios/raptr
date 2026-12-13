// Raptr Cloud against the made-up Cloud (@raptr/protocol/fake): signing in (a pretend
// passkey), its machine "friends-box" reached through the real `websocket` transport
// (the end-to-end handshake and sealing run in the page), adding a machine by its
// pairing code, the devices list, linking this computer, the web app (`?web`: no engine
// of its own) with its /pair and /device pages, and the phone layout at 390 px.
import { expect, type Page, test } from "@playwright/test";

function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  return errors;
}

/** Opens Settings at a section from the sidebar. (Flags like `?cloud` sit before the
 *  hash, and the router would read them into a hash's own query, so tests click.) */
async function openSettings(page: Page, section: string) {
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Settings" })
    .getByRole("navigation", { name: "Settings" })
    .getByRole("button", { name: section })
    .click();
}

async function signIn(page: Page) {
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(settings.getByText("Signed in as Ada")).toBeVisible();
}

test("signed out, Raptr Cloud shows only in Settings", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  await expect(nav.getByText("Survival SMP")).toBeVisible();
  await expect(nav.getByText("friends-box")).toHaveCount(0);
  await page.goto("/#/?settings=cloud");
  await expect(
    page.getByRole("dialog", { name: "Settings" }).getByRole("button", {
      name: "Sign in with a passkey",
    }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("sign in, and a Cloud machine's servers come through end to end", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/?settings=cloud");
  await signIn(page);
  // Devices, with this one marked.
  const devices = page.getByRole("list", { name: "Devices" });
  await expect(devices.getByText("Ada's iPhone")).toBeVisible();
  await expect(devices.getByText("This device")).toBeVisible();
  await page.keyboard.press("Escape");

  // The account's machine joins the sidebar, like an SSH machine.
  const nav = page.getByRole("navigation", { name: "Servers" });
  const box = nav.getByRole("region", { name: "friends-box" });
  await expect(box.getByText("Friends SMP")).toBeVisible();
  await expect(box.getByText("Connected")).toBeAttached();
  await box.getByText("Friends SMP").click();
  await page.waitForURL(/#\/m\/mch_fakefriendsbox\/servers\/friends\/console/);
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Friends SMP", exact: true }),
  ).toBeVisible();
  // Its files, read through the sealed session.
  await page
    .getByRole("navigation", { name: "Server" })
    .getByRole("link", { name: "Files" })
    .click();
  await expect(page.getByText("server.properties").first()).toBeVisible();
  expect(errors).toEqual([]);
});

test("revoke another device, then sign out", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/?settings=cloud");
  await signIn(page);
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Remove Ada's iPhone" }).click();
  await page
    .getByRole("dialog", { name: "Remove Ada's iPhone?" })
    .getByRole("button", { name: "Remove" })
    .click();
  await expect(
    settings.getByRole("list", { name: "Devices" }).getByText("Ada's iPhone"),
  ).toHaveCount(0);
  await settings.getByRole("button", { name: "Sign out" }).first().click();
  await page
    .getByRole("dialog", { name: "Sign out of Raptr Cloud?" })
    .getByRole("button", { name: "Sign out" })
    .click();
  await expect(settings.getByRole("button", { name: "Sign in with a passkey" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(
    page.getByRole("navigation", { name: "Servers" }).getByText("friends-box"),
  ).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("add a machine with a code from Raptr Cloud", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?cloud#/");
  await openSettings(page, "Machines");
  await page.getByRole("button", { name: "Add a machine" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a machine" });
  await dialog.getByRole("tab", { name: "With a code from Raptr Cloud" }).click();
  const code = dialog.getByLabel("Code");
  // A wrong code says so.
  await code.fill("abcd efgh");
  await dialog.getByRole("button", { name: "Add machine" }).click();
  await expect(dialog.getByRole("alert")).toContainText("wrong or has expired");
  // The machine's code, typed loosely, adds it.
  await code.fill("wxyz2345");
  await dialog.getByLabel("Name (optional)").fill("Ada's PC");
  await dialog.getByRole("button", { name: "Add machine" }).click();
  await expect(dialog).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(
    page.getByRole("navigation", { name: "Servers" }).getByRole("region", { name: "Ada's PC" }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("link this computer in one click", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?cloud#/");
  await openSettings(page, "Raptr Cloud");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings.getByText("Not linked.")).toBeVisible();
  await settings.getByRole("button", { name: "Link this computer" }).click();
  await expect(settings.getByText("Connected to Raptr Cloud")).toBeVisible();
  // Who it's linked to stays on show.
  await expect(settings.getByText("Linked to Ada")).toBeVisible();
  await page.keyboard.press("Escape");
  // It's this computer: its Cloud twin doesn't show as another machine.
  const nav = page.getByRole("navigation", { name: "Servers" });
  await expect(nav.getByRole("region", { name: "friends-box" })).toBeVisible();
  await expect(nav.getByRole("region", { name: "studio" })).toHaveCount(0);
  // Unlink.
  await openSettings(page, "Raptr Cloud");
  await settings.getByRole("button", { name: "Unlink" }).click();
  await page
    .getByRole("dialog", { name: "Unlink this computer?" })
    .getByRole("button", { name: "Unlink" })
    .click();
  await expect(settings.getByText("Not linked.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("someone else's claim on this computer's code asks first", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?cloud#/");
  await page.waitForFunction(() => "__raptrCloud" in globalThis);
  await page.evaluate(() => {
    const cloud = (globalThis as { __raptrCloud?: { claimAs: unknown } }).__raptrCloud;
    if (cloud) cloud.claimAs = { id: "usr_eve", name: "Eve", email: "eve@example.com" };
  });
  await openSettings(page, "Raptr Cloud");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Link this computer" }).click();
  await expect(
    settings.getByText("Link to Eve (eve@example.com)'s Raptr Cloud account?"),
  ).toBeVisible();
  await settings.getByRole("button", { name: "It's not me" }).click();
  await expect(settings.getByText("Not linked.")).toBeVisible();
  expect(errors).toEqual([]);
});

test.describe("the web app", () => {
  test("signs in on its home, and lists the account's machines", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/?web#/");
    // No engine of its own: no local servers, no Databases.
    const nav = page.getByRole("navigation", { name: "Servers" });
    await expect(nav.getByText("Survival SMP")).toHaveCount(0);
    await expect(nav.getByRole("link", { name: "Databases" })).toHaveCount(0);
    await page.getByRole("button", { name: "Sign in with a passkey" }).click();
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    const card = page.getByRole("listitem").filter({ hasText: "friends-box" });
    await expect(card.getByText("Friends SMP")).toBeVisible();
    await expect(nav.getByRole("region", { name: "friends-box" })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("/pair?code= adds the machine after signing in", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/pair?web&code=WXYZ-2345");
    await expect(page).toHaveURL(/#\/pair\?/);
    await page.getByRole("button", { name: "Sign in with a passkey" }).click();
    await expect(page.getByLabel("Code")).toHaveValue("WXYZ-2345");
    await page.getByRole("button", { name: "Add machine" }).click();
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    await expect(page.getByRole("listitem").filter({ hasText: "adas-pc" })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("/device asks for the code by hand and shows what's asking", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/device?web&cloud&code=QRST-UVWX");
    // A code in the link isn't trusted: it's typed.
    const code = page.getByLabel("Code from the Raptr app");
    await expect(code).toHaveValue("");
    await code.fill("qrst uvwx");
    await page.getByRole("button", { name: "Continue" }).click();
    await expect(page.getByText("Ada's MacBook wants to sign in to your account")).toBeVisible();
    await expect(page.getByText("Lyon, FR · 203.0.113.7")).toBeVisible();
    await page.getByRole("button", { name: "Approve" }).click();
    await expect(page.getByRole("status")).toContainText("is signed in");
    expect(errors).toEqual([]);
  });
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true });

  /** Nothing is wider than the screen. */
  async function fits(page: Page) {
    const wide = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(wide).toBeLessThanOrEqual(390);
  }

  test("the sidebar is a drawer, and a server's page fits", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/?web&cloud#/");
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    await fits(page);
    // The sidebar starts closed; the toggle opens it over the screen.
    const nav = page.getByRole("navigation", { name: "Servers" });
    await expect(nav).toHaveCount(0);
    await page.getByRole("button", { name: "Show the sidebar" }).click();
    await expect(nav).toBeVisible();
    await nav.getByRole("region", { name: "friends-box" }).getByText("Friends SMP").click();
    // Going somewhere closes it.
    await expect(nav).toHaveCount(0);
    await expect(
      page.getByRole("main").getByRole("heading", { level: 1, name: "Friends SMP", exact: true }),
    ).toBeVisible();
    await fits(page);
    // The tabs scroll sideways rather than widening the page.
    await page
      .getByRole("navigation", { name: "Server" })
      .getByRole("link", { name: "Files" })
      .click();
    await expect(page.getByText("server.properties").first()).toBeVisible();
    await fits(page);
    // Settings, at phone width.
    await page.getByRole("button", { name: "Show the sidebar" }).click();
    await openSettings(page, "Raptr Cloud");
    await expect(
      page.getByRole("dialog", { name: "Settings" }).getByText("Signed in as Ada"),
    ).toBeVisible();
    await fits(page);
    expect(errors).toEqual([]);
  });
});
