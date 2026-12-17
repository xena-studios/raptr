// Servers on other machines, against the fake engine's made-up machines: "box" (a Linux
// box with Raptr and two servers) and "pi" (reachable, without Raptr until installed).
import { expect, type Page, test } from "@playwright/test";

function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  return errors;
}

test("with no machines added, nothing about machines shows", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  await expect(nav.getByText("Survival SMP")).toBeVisible();
  // The + is still the plain New server link, and there are no machine sections.
  await expect(nav.getByRole("link", { name: "New server" })).toBeVisible();
  await expect(nav.getByRole("region", { name: "This Mac" })).toHaveCount(0);
  await expect(nav.getByText("This PC")).toHaveCount(0);
  await page.goto("/#/new");
  await expect(page.getByRole("group", { name: "Machine" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("add a machine from Settings, and browse its servers", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/?settings=machines");
  await expect(page.getByText("No machines yet.")).toBeVisible();
  await page.getByRole("button", { name: "Add a machine" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a machine" });
  await expect(dialog.getByText("Raptr signs in with your SSH keys")).toBeVisible();
  // The hosts in ~/.ssh/config are offered.
  await dialog.getByRole("button", { name: "box", exact: true }).click();
  await expect(dialog.getByLabel("SSH host")).toHaveValue("box");
  await dialog.getByRole("button", { name: "Add machine" }).click();
  await expect(dialog).toBeHidden();
  await page.keyboard.press("Escape");

  // The sidebar now groups servers by machine.
  const nav = page.getByRole("navigation", { name: "Servers" });
  const box = nav.getByRole("region", { name: "box" });
  await expect(box.getByText("Network Lobby")).toBeVisible();
  await expect(box.getByText("Connected")).toBeAttached();
  await expect(
    nav.getByRole("region", { name: /This (Mac|PC)/ }).getByText("Survival SMP"),
  ).toBeVisible();

  // Its server opens under the machine's address, with its own data.
  await box.getByText("Network Lobby").click();
  await page.waitForURL(/#\/m\/box\/servers\/lobby\/console/);
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Network Lobby", exact: true }),
  ).toBeVisible();
  // Tabs stay on the machine.
  await page
    .getByRole("navigation", { name: "Server" })
    .getByRole("link", { name: "Files" })
    .click();
  await page.waitForURL(/#\/m\/box\/servers\/lobby\/files/);
  await expect(page.getByText("server.properties").first()).toBeVisible();
  expect(errors).toEqual([]);
});

test("things that need this computer are hidden on another machine", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/m/box/servers/lobby/files");
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Network Lobby", exact: true }),
  ).toBeVisible();
  // No "open the folder here" menu in the header.
  await expect(page.getByRole("button", { name: "Open the server's folder" })).toHaveCount(0);
  // A file's menu: no editor, Finder or terminal; Download instead of Save a copy.
  await page.getByText("server.properties").first().click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Open", exact: true })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Open in your editor" })).toHaveCount(0);
  await expect(page.getByRole("menuitem", { name: /Show in/ })).toHaveCount(0);
  await expect(page.getByRole("menuitem", { name: "Download" })).toBeVisible();
  await page.keyboard.press("Escape");

  // The same server type on this computer still has them.
  await page.goto("/?machines#/servers/smp/files");
  await expect(page.getByRole("button", { name: "Open the server's folder" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("upload a file to another machine's server, with progress", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/m/box/servers/lobby/files");
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Network Lobby", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "New", exact: true }).click();
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("menuitem", { name: "Upload files…" }).click();
  await (await chooser).setFiles({
    name: "notes.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("hello from this computer\n".repeat(2000)),
  });
  await expect(page.getByText("Uploaded notes.txt")).toBeVisible();
  await expect(page.getByText("notes.txt").first()).toBeVisible();
  // It's on box, not here.
  await page.goto("/?machines#/servers/smp/files");
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Survival SMP", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("notes.txt")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a machine without Raptr offers to install it", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  await nav.getByRole("button", { name: "New server or machine" }).click();
  await page.getByRole("menuitem", { name: "Add a machine…" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("SSH host").fill("pi");
  await dialog.getByLabel("Name (optional)").fill("Pi");
  await dialog.getByRole("button", { name: "Add machine" }).click();
  await expect(dialog.getByText("Raptr isn't on Pi yet")).toBeVisible();
  await dialog.getByRole("button", { name: "Install Raptr there" }).click();
  await expect(dialog.getByRole("log", { name: "Output" })).toContainText("Downloading Raptr");
  await expect(page.getByText("Raptr is running on Pi")).toBeVisible();
  const pi = nav.getByRole("region", { name: "Pi" });
  await expect(pi.getByText("No servers yet.")).toBeVisible();

  // A host that doesn't exist says so in plain words.
  await nav.getByRole("button", { name: "New server or machine" }).click();
  await page.getByRole("menuitem", { name: "Add a machine…" }).click();
  await page.getByRole("dialog").getByLabel("SSH host").fill("nowhere");
  await page.getByRole("dialog").getByRole("button", { name: "Add machine" }).click();
  await expect(page.getByRole("alert")).toContainText("Couldn't reach nowhere");
  expect(errors).toEqual([]);
});

test("a rented box reached as root gets a user for Raptr", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  await nav.getByRole("button", { name: "New server or machine" }).click();
  await page.getByRole("menuitem", { name: "Add a machine…" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("SSH host").fill("root@vps");
  await dialog.getByLabel("Name (optional)").fill("VPS");
  await dialog.getByRole("button", { name: "Add machine" }).click();
  await dialog.getByRole("button", { name: "Install Raptr there" }).click();
  // install.sh won't set the service up as root: the dialog offers to make a user.
  await expect(dialog.getByText("Make a user for Raptr on VPS?")).toBeVisible();
  await expect(dialog.getByText(/Let the SSH keys that sign in as root/)).toBeVisible();
  await dialog.getByRole("button", { name: "Make the user and install" }).click();
  await expect(page.getByText("Raptr is running on VPS")).toBeVisible();
  await expect(nav.getByRole("region", { name: "VPS" }).getByText("No servers yet.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("an offline machine keeps its servers, greyed, and reconnects", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/m/box/servers/lobby/console");
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Network Lobby", exact: true }),
  ).toBeVisible();
  await page.evaluate(() =>
    (
      globalThis as unknown as {
        __raptrMachines: { setOffline(m: string, o: boolean): void };
      }
    ).__raptrMachines.setOffline("box", true),
  );
  await expect(page.getByText("can't be reached right now")).toBeVisible();
  const box = page
    .getByRole("navigation", { name: "Servers" })
    .getByRole("region", { name: "box" });
  await expect(box.getByText("Network Lobby")).toBeVisible();
  await expect(box.getByText("Reconnecting…")).toBeVisible();
  // Still the page, not an error.
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Network Lobby", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Reconnect now" }).click();
  await expect(page.getByText("can't be reached right now")).toBeHidden();
  expect(errors).toEqual([]);
});

test("an older Raptr on a machine shows the update note", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  await expect(nav.getByText("Network Lobby")).toBeVisible();
  await page.evaluate(() => {
    const fleet = (
      globalThis as unknown as {
        __raptrMachines: { setVersion(m: string, v: string): void; reconnect(m: string): void };
      }
    ).__raptrMachines;
    fleet.setVersion("box", "0.8.0");
    fleet.reconnect("box");
  });
  await nav.getByText("Network Lobby").click();
  await expect(page.getByText("runs Raptr 0.8.0; update it to use everything")).toBeVisible();
  await page.getByRole("button", { name: "Update", exact: true }).click();
  await expect(page.getByText("Updated Raptr on box")).toBeVisible();
  await expect(page.getByText("update it to use everything")).toBeHidden();
  expect(errors).toEqual([]);
});

test("make a server on another machine", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/new");
  const picker = page.getByRole("group", { name: "Machine" });
  await expect(picker).toBeVisible();
  await picker.getByRole("button", { name: "box" }).click();
  await page.waitForURL(/machine=box/);
  await expect(picker.getByRole("button", { name: "box" })).toHaveAttribute("aria-pressed", "true");
  // Importing on a machine elsewhere means uploading an archive.
  await page.getByRole("button", { name: "Import" }).click();
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Upload a server (.zip)", exact: true }),
  ).toBeVisible();
  await expect(page).toHaveURL(/machine=box/);
  expect(errors).toEqual([]);
});

test("another machine's databases are its own, without local-only tools", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/");
  const box = page
    .getByRole("navigation", { name: "Servers" })
    .getByRole("region", { name: "box" });
  await expect(box.getByText("Network Lobby")).toBeVisible();
  await box.getByRole("button", { name: /^box/ }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Databases" }).click();
  await page.waitForURL(/#\/m\/box\/databases$/);
  // A database made on box's host is on box, not here.
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Databases", exact: true }),
  ).toBeVisible();
  // Its links stay on box.
  await page.getByRole("main").locator('a[href*="/m/box/databases/"]').first().click();
  await page.waitForURL(/#\/m\/box\/databases\/mariadb$/);
  await page.getByRole("textbox", { name: "New database's name" }).fill("boxdb");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  const card = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Delete boxdb" }) });
  await expect(card).toBeVisible();
  // Import and export take a path on this computer: not offered for box.
  await expect(card.getByRole("button", { name: "Browse boxdb" })).toBeVisible();
  await expect(card.getByRole("button", { name: "Import into boxdb" })).toHaveCount(0);
  await expect(card.getByRole("button", { name: "Export boxdb" })).toHaveCount(0);
  // Browsing stays on box.
  await card.getByRole("button", { name: "Browse boxdb" }).click();
  await page.waitForURL(/#\/m\/box\/databases\/mariadb\/boxdb$/);

  await page.goto("/?machines#/databases/mariadb");
  await expect(page.getByRole("textbox", { name: "New database's name" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Delete boxdb" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a server deleted on another machine leaves its open page", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/?machines#/m/box/servers/creative/console");
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Creative World", exact: true }),
  ).toBeVisible();
  // Deleted there (from its own command line, say).
  await page.evaluate(() =>
    (
      globalThis as unknown as {
        __raptrMachines: {
          transport(m: string): { call(method: string, params: object): Promise<unknown> };
        };
      }
    ).__raptrMachines
      .transport("box")
      .call("delete_server", { id: "creative", confirm: true }),
  );
  await page.waitForURL(/#\/$/);
  await expect(
    page.getByRole("navigation", { name: "Servers" }).getByText("Creative World"),
  ).toHaveCount(0);
  expect(errors).toEqual([]);
});
