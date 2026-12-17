// Raptr Cloud against the made-up Cloud (@raptr/protocol/fake): signing in (an email link,
// GitHub, a pretend passkey, and the second step), the account, its providers and security, its machine "friends-box" reached through the real `websocket` transport
// (the end-to-end handshake and sealing run in the page), adding a machine by its
// pairing code, the devices list, linking this computer, the web app (`?web`: no engine
// of its own) with its /pair and /device pages, and the phone layout at 390 px.
import { crc32, deflateSync } from "node:zlib";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { settled } from "./settle.ts";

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
    .getByRole("button", { name: section, exact: true })
    .click();
}

/** Moves to another section while Settings is open. */
async function openSection(page: Page, section: string) {
  await page
    .getByRole("dialog", { name: "Settings" })
    .getByRole("navigation", { name: "Settings" })
    .getByRole("button", { name: section, exact: true })
    .click();
}

async function signIn(page: Page) {
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(settings.getByText("Signed in as Ada")).toBeVisible();
}

/** No WCAG A/AA violations on the page (or in its open dialog). */
async function accessible(page: Page) {
  await settled(page);
  const modal = (await page.locator('[role="dialog"]').count()) > 0;
  let builder = new AxeBuilder({ page });
  if (modal) builder = builder.include('[role="dialog"]');
  const results = await builder
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .exclude("[data-base-ui-focus-guard]")
    .analyze();
  // What axe saw (colours and ratios), so a failure on CI says why.
  if (results.violations.length)
    console.log(
      results.violations
        .flatMap((v) => v.nodes.map((n) => `${v.id} ${n.target.join(" ")}: ${n.failureSummary}`))
        .join("\n"),
    );
  expect(
    results.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`),
  ).toEqual([]);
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
  await openSection(page, "Devices");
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
  await openSection(page, "Devices");
  await settings.getByRole("button", { name: "Remove Ada's iPhone" }).click();
  await page
    .getByRole("dialog", { name: "Remove Ada's iPhone?" })
    .getByRole("button", { name: "Remove" })
    .click();
  await expect(
    settings.getByRole("list", { name: "Devices" }).getByText("Ada's iPhone"),
  ).toHaveCount(0);
  await openSection(page, "Profile");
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
  await openSettings(page, "Machines");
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
  await openSettings(page, "Machines");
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
  await openSettings(page, "Machines");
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
    // A real path in the web app: no `#/`.
    await expect(page).toHaveURL(/\/pair\?web&code=WXYZ-2345$/);
    await page.getByRole("button", { name: "Sign in with a passkey" }).click();
    await expect(page.getByRole("textbox", { name: "Code" })).toHaveValue("WXYZ-2345");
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
    // 2FA is on: approving a desktop takes a fresh check.
    await page.getByRole("button", { name: "Approve" }).click();
    await expect(page.getByText("Confirm it's you to approve Ada's MacBook.")).toBeVisible();
    await page.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByRole("status")).toContainText("is signed in");
    expect(errors).toEqual([]);
  });
});

test.describe("email-based accounts", () => {
  test("the sign-in page leads with email, and an emailed link signs in", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/signin?web");
    const main = page.getByRole("main");
    for (const p of ["GitHub", "Google", "Discord"])
      await expect(main.getByRole("button", { name: `Continue with ${p}` })).toBeVisible();
    await expect(main.getByRole("button", { name: "Sign in with a passkey" })).toBeVisible();
    await accessible(page);
    await main.getByLabel("Email").fill("ada@example.com");
    await main.getByRole("button", { name: "Continue with email" }).click();
    await expect(main.getByRole("status")).toContainText("Check your email");
    await expect(main.getByRole("status")).toContainText("Check spam");
    await expect(main.getByRole("link", { name: "support@raptr.dev" })).toBeVisible();
    // The link from the email: its token is read from the fragment, then dropped. Opening it
    // only says who it signs in (mail scanners open links): the button uses it.
    await page.goto("/signin/email?web#token=fake-email-link");
    expect(page.url()).not.toContain("fake-email-link");
    const button = main.getByRole("button", { name: "Sign in as ada@example.com" });
    await expect(button).toBeVisible();
    await accessible(page);
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toHaveCount(0);
    await button.click();
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("with 2FA on, the link asks for a passkey, a code or a recovery code", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/signin/email?web#token=fake-email-2fa");
    const main = page.getByRole("main");
    await main.getByRole("button", { name: "Sign in as ada@example.com" }).click();
    await expect(main.getByRole("heading", { name: "One more step" })).toBeVisible();
    await expect(main.getByRole("button", { name: "Use your passkey" })).toBeVisible();
    await accessible(page);
    await main.getByLabel("Code from your authenticator app").fill("000000");
    await main.getByRole("button", { name: "Sign in", exact: true }).click();
    await expect(main.getByRole("alert")).toContainText("isn't right");
    await main.getByRole("button", { name: "Use a recovery code" }).click();
    await main.getByLabel("Recovery code").fill("ABCD EFGH JKMN");
    await main.getByRole("button", { name: "Sign in", exact: true }).click();
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("a new email's link confirms only when the button is pressed", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/signin/email?cloud#confirm=fake-email-confirm");
    const main = page.getByRole("main");
    expect(page.url()).not.toContain("fake-email-confirm");
    await expect(main.getByText("ada@new.example")).toBeVisible();
    await accessible(page);
    await expect(main.getByText("Your email is confirmed.")).toHaveCount(0);
    await main.getByRole("button", { name: "Confirm new email" }).click();
    await expect(main.getByRole("status")).toContainText("Your email is confirmed.");
    expect(errors).toEqual([]);
  });

  test("the passkey finishes the second step too", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/signin?web&mfa=mfa_fakeflow");
    const main = page.getByRole("main");
    await main.getByRole("button", { name: "Use your passkey" }).click();
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("Continue with GitHub signs in; a provider's error is explained", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/signin?web&error=email_unverified");
    const main = page.getByRole("main");
    await expect(main.getByRole("alert")).toContainText("no verified email");
    await main.getByRole("button", { name: "Continue with GitHub" }).click();
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("Settings: account, connecting GitHub, and security", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/?cloud#/");
    await openSettings(page, "Sign-in & security");
    const settings = page.getByRole("dialog", { name: "Settings" });
    await expect(settings.getByText("ada@example.com")).toBeVisible();
    await settings
      .getByRole("list", { name: "Connected accounts" })
      .getByRole("button", { name: "Connect GitHub" })
      .click();
    // 2FA is on: connecting takes a fresh check with the passkey the account has.
    await expect(settings.getByText("Confirm it's you to connect GitHub.")).toBeVisible();
    await accessible(page);
    await settings.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Connected GitHub")).toBeVisible();
    await expect(
      page.getByRole("dialog", { name: "Settings" }).getByRole("button", {
        name: "Disconnect GitHub",
      }),
    ).toBeVisible();

    // Changing the email with 2FA on asks for a second factor first.
    await settings.getByRole("button", { name: "Change email" }).click();
    await settings.getByLabel("New email").fill("ada@new.example");
    await settings.getByRole("button", { name: "Send the link" }).click();
    await settings.getByLabel("Recovery code").fill("abcd-efgh-jkmn");
    await settings.getByRole("button", { name: "Confirm", exact: true }).click();
    await expect(settings.getByRole("status")).toContainText("We sent a link to ada@new.example");

    // The only passkey is the only second factor: removing it turns 2FA off, after a check.
    const security = settings.getByRole("list", { name: "Security" });
    await security.getByRole("button", { name: "Remove iCloud Keychain" }).click();
    await settings.getByRole("button", { name: "Use your passkey" }).click();
    await expect(security.getByText("iCloud Keychain")).toHaveCount(0);

    // The authenticator app, the first factor again: recovery codes, shown once.
    await security.getByRole("button", { name: "Set up" }).click();
    await expect(
      settings.getByRole("img", { name: "QR code for your authenticator app" }),
    ).toBeVisible();
    await expect(settings.getByText("JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")).toBeVisible();
    await accessible(page);
    await settings.getByLabel("Code from the app").fill("123456");
    await settings.getByRole("button", { name: "Turn on" }).click();
    const codes = settings.getByRole("list", { name: "Recovery codes" });
    await expect(codes.getByRole("listitem")).toHaveCount(10);
    await accessible(page);
    await settings.getByRole("button", { name: "I saved them" }).click();
    await expect(
      settings.getByRole("list", { name: "Security" }).getByText("10 left"),
    ).toBeVisible();
    expect(errors).toEqual([]);
  });
});

test.describe("the profile and the account", () => {
  // A 2×1 PNG: decoded, cropped and made 256×256 WebP (or JPEG) in the page before upload.
  const PNG = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAEUlEQVR4nGP4z8DwHwQZQAwAXbAI+K0bHXgAAAAASUVORK5CYII=",
    "base64",
  );
  /** A `side`×`side` PNG of random pixels: the hardest picture there is to make small. */
  const noisePng = (side: number): Buffer => {
    const chunk = (type: string, data: Buffer) => {
      const len = Buffer.alloc(4);
      len.writeUInt32BE(data.length);
      const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
      const crc = Buffer.alloc(4);
      crc.writeUInt32BE(crc32(body));
      return Buffer.concat([len, body, crc]);
    };
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(side, 0);
    ihdr.writeUInt32BE(side, 4);
    ihdr.set([8, 2, 0, 0, 0], 8);
    const rows = Buffer.alloc((side * 3 + 1) * side);
    for (let i = 0; i < rows.length; i++)
      rows[i] = i % (side * 3 + 1) === 0 ? 0 : (Math.random() * 256) | 0;
    return Buffer.concat([
      Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      chunk("IHDR", ihdr),
      chunk("IDAT", deflateSync(rows)),
      chunk("IEND", Buffer.alloc(0)),
    ]);
  };

  test("a display name, an uploaded picture, a provider's picture, initials", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/?cloud#/");
    await openSettings(page, "Profile");
    const settings = page.getByRole("dialog", { name: "Settings" });
    // No picture yet: initials.
    await expect(settings.getByText("Signed in as Ada")).toBeVisible();
    await expect(settings.locator(".avatar-initials").first()).toHaveText("A");
    await accessible(page);
    // The name: empty isn't one; a new one saves.
    const name = settings.getByLabel("Display name");
    await name.fill("  ");
    await expect(settings.getByText("Your name can't be empty.")).toBeVisible();
    await expect(settings.getByRole("button", { name: "Save", exact: true })).toBeDisabled();
    await name.fill("Ada Lovelace");
    await settings.getByRole("button", { name: "Save", exact: true }).click();
    await expect(settings.getByText("Signed in as Ada Lovelace")).toBeVisible();
    await expect(settings.locator(".avatar-initials").first()).toHaveText("AL");
    // A picture from this device.
    const chooser = page.waitForEvent("filechooser");
    await settings.getByRole("button", { name: "Upload a picture" }).click();
    await (await chooser).setFiles({ name: "me.png", mimeType: "image/png", buffer: PNG });
    await expect(page.getByText("Picture changed")).toBeVisible();
    await expect(settings.locator(".avatar img").first()).toHaveAttribute(
      "src",
      /^data:image\/(webp|jpeg);base64,/,
    );
    // A busy photo still fits Raptr Cloud's 32 KB once made small here.
    const img = settings.locator(".avatar img").first();
    const before = await img.getAttribute("src");
    const busy = page.waitForEvent("filechooser");
    await settings.getByRole("button", { name: "Upload a picture" }).click();
    await (await busy).setFiles({
      name: "noise.png",
      mimeType: "image/png",
      buffer: noisePng(1200),
    });
    await expect(img).not.toHaveAttribute("src", before ?? "");
    await expect(img).toHaveAttribute("src", /^data:image\/(webp|jpeg);base64,/);
    await expect(page.getByText("Couldn't change your picture")).toHaveCount(0);
    await settings.getByRole("button", { name: "Remove", exact: true }).click();
    await expect(settings.locator(".avatar-initials").first()).toHaveText("AL");
    // Connect GitHub (with the passkey check), then use its picture.
    await openSection(page, "Sign-in & security");
    await settings.getByRole("button", { name: "Connect GitHub" }).click();
    await settings.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Connected GitHub")).toBeVisible();
    await openSection(page, "Profile");
    await settings.getByRole("button", { name: "Use my GitHub picture" }).click();
    await expect(page.getByText("Using your GitHub picture")).toBeVisible();
    await expect(settings.locator(".avatar img").first()).toHaveAttribute(
      "src",
      /^data:image\/svg\+xml/,
    );
    expect(errors).toEqual([]);
  });

  test("deleting the account takes its email typed, and a second factor", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/?cloud#/");
    await openSettings(page, "Profile");
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Delete account…" }).click();
    const ask = page.getByRole("dialog", { name: "Delete your Raptr Cloud account?" });
    const go = ask.getByRole("button", { name: "Delete account" });
    await expect(go).toBeDisabled();
    await ask.getByLabel("Type ada@example.com to confirm").fill("ada@example.com");
    await accessible(page);
    await go.click();
    // 2FA is on: a fresh check first.
    await expect(ask.getByText("Confirm it's you to delete your account.")).toBeVisible();
    await ask.getByRole("button", { name: "Use your passkey" }).click();
    await expect(page.getByText("Your account is deleted")).toBeVisible();
    await expect(settings.getByRole("button", { name: "Sign in with a passkey" })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("the only owner of a team is told to hand it over first", async ({ page }) => {
    await page.goto("/?cloud#/");
    await page.waitForFunction(() => "__raptrCloud" in globalThis);
    await page.evaluate(() => {
      const cloud = (globalThis as { __raptrCloud?: { actAs: (r: string) => void } }).__raptrCloud;
      cloud?.actAs("owner");
    });
    await page.evaluate(async () => {
      const c = (
        globalThis as { __raptrCloud?: { request: (...a: unknown[]) => Promise<unknown> } }
      ).__raptrCloud;
      // Bea leaves her organisation's ownership to Ada.
      await c?.request("PATCH", "/v1/orgs/org_fakebea/members/usr_fakebea", { role: "admin" });
    });
    await openSettings(page, "Profile");
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Delete account…" }).click();
    const ask = page.getByRole("dialog", { name: "Delete your Raptr Cloud account?" });
    await ask.getByLabel("Type ada@example.com to confirm").fill("ada@example.com");
    await ask.getByRole("button", { name: "Delete account" }).click();
    await ask.getByRole("button", { name: "Use your passkey" }).click();
    await expect(ask.getByRole("alert")).toContainText("only owner of Bea's SMP");
    await ask.getByRole("button", { name: "Go to Teams" }).click();
    await expect(settings.getByRole("heading", { name: "Organisations" })).toBeVisible();
  });

  test("a new account's email link asks for a name", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/signin/email?web#token=fake-email-new");
    const main = page.getByRole("main");
    await expect(
      main.getByRole("heading", { name: "Make your Raptr Cloud account" }),
    ).toBeVisible();
    await expect(main.getByText("new@example.com")).toBeVisible();
    await accessible(page);
    await main.getByLabel("What should people call you?").fill("Nova");
    await main.getByRole("button", { name: "Make my account" }).click();
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await expect(
      page.getByRole("dialog", { name: "Settings" }).getByText("Signed in as Nova"),
    ).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("signing out of the web app closes the settings over its sign-in screen", async ({
    page,
  }) => {
    const errors = watchErrors(page);
    await page.goto("/signin/email?web#token=fake-email-new");
    const main = page.getByRole("main");
    await main.getByLabel("What should people call you?").fill("Nova");
    await main.getByRole("button", { name: "Make my account" }).click();
    await expect(main.getByRole("heading", { name: "Machines", exact: true })).toBeVisible();
    await openSettings(page, "Profile");
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Sign out" }).first().click();
    await page
      .getByRole("dialog", { name: "Sign out of Raptr Cloud?" })
      .getByRole("button", { name: "Sign out" })
      .click();
    await expect(main.getByRole("heading", { name: "Sign in to Raptr Cloud" })).toBeVisible();
    await expect(settings).toHaveCount(0);
    expect(new URL(page.url()).search).not.toContain("settings");
    expect(errors).toEqual([]);
  });

  test("settings open at a section by address, in the web app too", async ({ page }) => {
    await page.goto("/?web&settings=appearance");
    await expect(
      page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: /Daylight/ }),
    ).toBeVisible();
    expect(new URL(page.url()).hash).toBe("");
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
    // Settings, at phone width: its sections are a picker at the top.
    await page.getByRole("button", { name: "Show the sidebar" }).click();
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByLabel("Settings section").selectOption({ label: "Profile" });
    await expect(settings.getByText("Signed in as Ada")).toBeVisible();
    await fits(page);
    await settings.getByLabel("Settings section").selectOption({ label: "Teams" });
    await expect(settings.getByText("Run your servers with friends or staff")).toBeVisible();
    await fits(page);
    expect(errors).toEqual([]);
  });
});
