// Teams against the made-up Cloud: someone on their own sees no team screens until they
// ask; an organisation with an invite link, a machine moved into it, and a service
// account's API token (shown once, with the MCP command and what it may do); joining
// Bea's organisation from her invite link; and friends-box as a viewer, an operator and
// a protected server's owner (its sessions carry that role's permissions, enforced by
// the fake engine as the real one does), and what a team member can't change on a server
// that runs on the computer itself.
import { expect, type Page, test } from "@playwright/test";

function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  return errors;
}

type FakeCloud = {
  actAs: (role: string, grants?: { target: string; permissions: string[] }[]) => void;
  engineOf: (id: string) => { call: (m: string, p: object) => Promise<unknown> } | undefined;
};

/** Opens Settings → Raptr Cloud, first doing `before` to the made-up Cloud. */
async function openCloud(page: Page, before?: (cloud: FakeCloud) => void | Promise<void>) {
  await page.goto("/#/?settings=cloud");
  if (before) {
    await page.waitForFunction(() => "__raptrCloud" in globalThis);
    await page.evaluate(`(${before.toString()})(globalThis.__raptrCloud)`);
  }
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(settings.getByText("Signed in as Ada")).toBeVisible();
  return settings;
}

/** Opens friends-box's server from the sidebar. */
async function openFriends(page: Page) {
  await page.keyboard.press("Escape");
  const box = page.getByRole("navigation", { name: "Servers" }).getByRole("region", {
    name: "friends-box",
  });
  await box.getByText("Friends SMP").click();
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Friends SMP", exact: true }),
  ).toBeVisible();
  return box;
}

test("on your own: no team screens until you make an organisation", async ({ page }) => {
  const errors = watchErrors(page);
  const settings = await openCloud(page);
  await expect(settings.getByRole("heading", { name: "Organisations" })).toHaveCount(0);
  await expect(settings.getByRole("list", { name: "Members" })).toHaveCount(0);
  await settings.getByText("Working with others?").click();
  await settings.getByRole("button", { name: "Create an organisation" }).click();
  const made = page.getByRole("dialog", { name: "New organisation" });
  await made.getByLabel("Name").fill("SMP staff");
  await made.getByRole("button", { name: "Create" }).click();
  await expect(settings.getByRole("heading", { name: "Organisations" })).toBeVisible();
  await expect(settings.getByRole("list", { name: "Members" }).getByText("You")).toBeVisible();

  // An invite link, copied, listed, then revoked.
  await settings.getByRole("button", { name: "Invite", exact: true }).click();
  const invite = page.getByRole("dialog", { name: "Invite someone to SMP staff" });
  await invite.getByLabel("Role").selectOption("viewer");
  await invite.getByRole("button", { name: "Create link" }).click();
  await expect(invite.getByLabel("Invite link")).toHaveValue(/\/invite\/inv-/);
  await invite.getByRole("button", { name: "Done" }).click();
  await settings.getByRole("tab", { name: "Invites" }).click();
  const invites = settings.getByRole("list", { name: "Invites" });
  await expect(invites.getByText("Viewer")).toBeVisible();
  await invites.getByRole("button", { name: "Revoke" }).click();
  await expect(settings.getByText("No invites waiting")).toBeVisible();

  // The audit log saw it all, and downloads as CSV.
  await settings.getByRole("tab", { name: "Audit log" }).click();
  await expect(settings.getByRole("list", { name: "Audit log" })).toContainText("made an invite");
  const download = page.waitForEvent("download");
  await settings.getByRole("button", { name: "CSV" }).click();
  expect((await download).suggestedFilename()).toMatch(/^raptr-audit-.*\.csv$/);
  expect(errors).toEqual([]);
});

test("a machine moved in, and an API token shown once with what it may do", async ({ page }) => {
  const errors = watchErrors(page);
  const settings = await openCloud(page);
  await settings.getByText("Working with others?").click();
  await settings.getByRole("button", { name: "Create an organisation" }).click();
  const made = page.getByRole("dialog", { name: "New organisation" });
  await made.getByLabel("Name").fill("SMP staff");
  await made.getByRole("button", { name: "Create" }).click();
  await expect(settings.getByRole("heading", { name: "Organisations" })).toBeVisible();
  await page.keyboard.press("Escape");

  // Move friends-box in, from its menu.
  const nav = page.getByRole("navigation", { name: "Servers" });
  await nav
    .getByRole("region", { name: "friends-box" })
    .getByRole("button", { name: /friends-box/ })
    .click({ button: "right" });
  await page.getByRole("menuitem", { name: "Move to organisation…" }).click();
  const move = page.getByRole("dialog", { name: "Move friends-box to another organisation" });
  await move.getByLabel("Organisation").selectOption({ label: "SMP staff" });
  await move.getByRole("button", { name: "Move" }).click();
  await expect(move).toBeHidden();

  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await settings
    .getByRole("navigation", { name: "Settings" })
    .getByRole("button", { name: "Raptr Cloud" })
    .click();
  await settings.getByRole("tab", { name: "SMP staff" }).click();
  await settings.getByRole("tab", { name: "Service accounts" }).click();
  await settings.getByRole("button", { name: "New service account" }).click();
  const account = page.getByRole("dialog", { name: "New service account" });
  await account.getByLabel("Name").fill("Status bot");
  await account.getByLabel("Role").selectOption("viewer");
  await account.getByRole("button", { name: "Create" }).click();
  const card = settings.getByRole("listitem", { name: "Status bot" });
  await expect(card).toContainText("Viewer: See it, Read the console");
  await expect(card).toContainText("Made by Ada");

  await card.getByRole("button", { name: "New token" }).click();
  const named = page.getByRole("dialog", { name: "New token for Status bot" });
  await named.getByLabel("Token name").fill("status-page");
  await named.getByRole("button", { name: "Create" }).click();
  const shown = page.getByRole("dialog", { name: "status-page is ready" });
  // rat_<id>.<secret> from Cloud, then the key this app made: `.<d>` (32 bytes, base64url).
  await expect(shown.getByLabel("API token")).toHaveValue(
    /^rat_apt_[a-z0-9]+\.[a-z0-9]+\.[A-Za-z0-9_-]{43}$/,
  );
  await expect(shown).toContainText("only time it's shown");
  await expect(shown).toContainText("raptr mcp --cloud friends-box --token-file <path>");
  const scope = shown.getByRole("region", { name: "What it can do" });
  await expect(scope).toContainText("Viewer: See it, Read the console");
  await expect(scope).not.toContainText("Start");
  await shown.getByRole("button", { name: "Done" }).click();
  // Gone for good: listed by name only.
  await expect(card.getByRole("list", { name: "Status bot's tokens" })).toContainText(
    "status-page",
  );
  await expect(page.getByText(/rat_apt_/)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test.describe("an invite link", () => {
  test("shows who's inviting, then signs in and joins", async ({ page }) => {
    const errors = watchErrors(page);
    await page.goto("/invite/inv-fake-beas-smp?web");
    await expect(page).toHaveURL(/#\/invite\/inv-fake-beas-smp/);
    await expect(page.getByText("Bea invited you to Bea's SMP")).toBeVisible();
    await expect(page.getByText(/As operator/)).toBeVisible();
    await page.getByRole("button", { name: "Sign in with a passkey" }).click();
    await page.getByRole("button", { name: "Join Bea's SMP" }).click();
    await expect(page.getByRole("status")).toContainText("You're in Bea's SMP.");
    await page.getByRole("link", { name: "Go to your machines" }).click();
    await expect(
      page.getByRole("main").getByRole("heading", { name: "Machines", exact: true }),
    ).toBeVisible();
    await expect(page.getByRole("listitem").filter({ hasText: "beas-box" })).toBeVisible();
    expect(errors).toEqual([]);
  });

  test("says so kindly when it was used already", async ({ page }) => {
    await page.goto("/invite/inv-fake-used?web");
    await expect(page.getByRole("alert")).toContainText("doesn't work any more");
  });
});

test("a viewer sees only status and the console", async ({ page }) => {
  const errors = watchErrors(page);
  await openCloud(page, (cloud) => cloud.actAs("viewer"));
  const box = await openFriends(page);
  const tabs = page.getByRole("navigation", { name: "Server", exact: true });
  await expect(page.getByText("You can watch this console.")).toBeVisible();
  await expect(tabs.getByRole("link", { name: "Activity" })).toBeVisible();
  for (const tab of ["Files", "Backups", "Settings", "Add-ons", "Databases"])
    await expect(tabs.getByRole("link", { name: tab })).toHaveCount(0);
  for (const button of ["Stop", "Restart", "Start"])
    await expect(page.getByRole("button", { name: button, exact: true })).toHaveCount(0);
  await expect(page.getByLabel("Command")).toHaveCount(0);
  // Its menu has nothing to do.
  await box.getByText("Friends SMP").click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Console" })).toBeVisible();
  for (const item of [/^Stop/, /^Delete/, /^Rename/, /^Files/])
    await expect(page.getByRole("menuitem", { name: item })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("an operator runs the server but can't delete it", async ({ page }) => {
  const errors = watchErrors(page);
  await openCloud(page, (cloud) => cloud.actAs("operator"));
  const box = await openFriends(page);
  const tabs = page.getByRole("navigation", { name: "Server", exact: true });
  await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  await expect(tabs.getByRole("link", { name: "Files" })).toBeVisible();
  await expect(tabs.getByRole("link", { name: "Settings" })).toHaveCount(0);
  await expect(page.getByLabel("Command")).toBeVisible();
  await box.getByText("Friends SMP").click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Stop" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: /^Delete/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("an operator can't change what runs on a server on the computer itself", async ({ page }) => {
  const errors = watchErrors(page);
  const native =
    "This server runs on the computer itself. Team members who can change its files could run programs as you. Run it in a container to share it safely.";
  await openCloud(page, (cloud) => cloud.actAs("operator"));
  await openFriends(page);
  const tabs = page.getByRole("navigation", { name: "Server", exact: true });
  // Friends SMP runs on the computer itself: files read-only, add-ons not here, and why.
  await tabs.getByRole("link", { name: "Files" }).click();
  await expect(page.getByRole("note")).toHaveText(native);
  await expect(page.getByRole("button", { name: "New", exact: true })).toHaveCount(0);
  await tabs.getByRole("link", { name: "Add-ons" }).click();
  await expect(page.getByRole("note")).toHaveText(native);

  // Crew Valheim runs in a container: the same operator changes its files.
  await page
    .getByRole("navigation", { name: "Servers" })
    .getByRole("region", { name: "friends-box" })
    .getByText("Crew Valheim")
    .click();
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Crew Valheim", exact: true }),
  ).toBeVisible();
  await tabs.getByRole("link", { name: "Files" }).click();
  await expect(page.getByRole("button", { name: "New", exact: true })).toBeVisible();
  await expect(page.getByRole("note")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("settings that change what runs show why, for an operator with settings", async ({ page }) => {
  const errors = watchErrors(page);
  await openCloud(page, (cloud) =>
    cloud.actAs("operator", [{ target: "machine", permissions: ["settings"] }]),
  );
  await openFriends(page);
  const tabs = page.getByRole("navigation", { name: "Server", exact: true });
  await tabs.getByRole("link", { name: "Settings" }).click();
  await expect(page.getByRole("note")).toContainText("This server runs on the computer itself.");
  await expect(page.getByRole("heading", { name: "Game settings" })).toHaveCount(0);
  await expect(page.getByLabel("Java", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Reinstall" })).toHaveCount(0);
  // What doesn't change what runs stays theirs.
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Automation", exact: true }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("a protected server asks why before it stops", async ({ page }) => {
  const errors = watchErrors(page);
  await openCloud(page, async (cloud) => {
    for (let i = 0; i < 100 && !cloud.engineOf("mch_fakefriendsbox"); i++)
      await new Promise((r) => setTimeout(r, 20));
    await cloud
      .engineOf("mch_fakefriendsbox")
      ?.call("server_settings_set", { id: "friends", protected: true });
  });
  await openFriends(page);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  const why = page.getByRole("dialog", { name: "Why are you stopping it?" });
  await expect(why).toContainText("Friends SMP is protected");
  await why.getByLabel("Reason").fill("Updating plugins");
  await why.getByRole("button", { name: "Stop" }).click();
  await expect(
    page.locator("header").getByRole("button", { name: "Start", exact: true }),
  ).toBeVisible();

  // The reason is in its activity, which exports.
  const tabs = page.getByRole("navigation", { name: "Server", exact: true });
  await tabs.getByRole("link", { name: "Activity" }).click();
  await page.getByRole("button", { name: "Stopped", exact: true }).first().click();
  await expect(page.getByText("Reason: Updating plugins")).toBeVisible();
  await page.getByRole("button", { name: "Export" }).click();
  const download = page.waitForEvent("download");
  await page.getByRole("menuitem", { name: "CSV (for a spreadsheet)" }).click();
  expect((await download).suggestedFilename()).toMatch(/^friends-activity-.*\.csv$/);

  // An owner sees the switch, on.
  await tabs.getByRole("link", { name: "Settings" }).click();
  await expect(page.getByRole("switch", { name: "Protected" })).toBeChecked();
  expect(errors).toEqual([]);
});
