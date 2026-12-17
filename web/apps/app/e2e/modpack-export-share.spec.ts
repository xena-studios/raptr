// A server from a Modrinth modpack (or a .mrpack file), Export server, and Share log,
// against the fake engine.
import { expect, type Page, test } from "@playwright/test";

/** Every console error on the page, so a flow fails on one. */
function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  return errors;
}

test("make a server from a Modrinth modpack", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/new");
  await page.getByRole("main").getByRole("button", { name: "Modrinth modpack" }).click();
  await expect(
    page.getByRole("heading", { level: 1, name: "New server from a modpack" }),
  ).toBeVisible();
  await page.getByLabel("Search modpacks").fill("all the mods");
  const packs = page.getByRole("list", { name: "Modpacks" });
  await expect(packs.getByRole("button")).toHaveCount(1);
  await packs.getByRole("button", { name: /All the Mods 10/ }).click();

  // Releases only, newest first, until betas are asked for.
  const versions = page.getByRole("radiogroup", { name: "Pack version" });
  await expect(versions.getByRole("radio")).toHaveCount(2);
  await expect(versions.getByRole("radio").first()).toHaveAttribute("aria-checked", "true");
  await page.getByRole("checkbox", { name: "Betas" }).click();
  await expect(versions.getByRole("radio")).toHaveCount(3);
  await versions.getByRole("radio", { name: /^3\.2/ }).click();
  const plan = page.getByRole("region", { name: "What it takes" });
  await expect(plan).toContainText("NeoForge 21.1.80, Minecraft 1.21.1");
  await expect(plan).toContainText("412 for the server");

  // Its name is the pack's unless changed; the EULA comes first.
  await expect(page.getByLabel("Name")).toHaveAttribute("placeholder", "All the Mods 10");
  const make = page.getByRole("button", { name: "Make the server" });
  await expect(make).toBeDisabled();
  await page.getByRole("checkbox", { name: /Minecraft End User License Agreement/ }).click();
  await make.click();
  await page.waitForURL(/servers\/all-the-mods-10\/console/);
  // It installs (the console shows the pack's files arriving), then it's ready.
  const header = page.getByRole("main").locator("header").first();
  await expect(header.getByText("Installing", { exact: true })).toBeVisible();
  await expect(header.getByText("Stopped", { exact: true })).toBeVisible({ timeout: 15_000 });
  expect(errors).toEqual([]);
});

test("make a server from a .mrpack file", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/new?mode=modpack");
  await page.getByLabel("File").fill("/Users/steve/Downloads/Skyblock Plus.mrpack");
  await page.getByRole("button", { name: "Use this file" }).click();
  await expect(page.getByRole("region", { name: "What it takes" })).toContainText(
    "Fabric 0.16.9, Minecraft 1.21.1",
  );
  await page.getByLabel("Name").fill("Skyblock");
  await page.getByLabel("Memory (MB)").fill("6144");
  await page.getByRole("checkbox", { name: /Minecraft End User License Agreement/ }).click();
  await page.getByRole("button", { name: "Make the server" }).click();
  await page.waitForURL(/servers\/skyblock\/console/);
  expect(errors).toEqual([]);
});

test("the Minecraft list offers modpacks too", async ({ page }) => {
  await page.goto("/#/new");
  await page.getByRole("tab", { name: "Minecraft" }).click();
  await page.getByRole("button", { name: /^Modrinth modpack A whole pack/ }).click();
  await expect(page).toHaveURL(/mode=modpack/);
  await expect(page.getByLabel("Search modpacks")).toBeVisible();
});

test("export a server from its menu, and download the .zip", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  await expect(nav.getByRole("link", { name: /Survival SMP/ })).toContainText("Running");
  await nav.getByText("Survival SMP").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Export server…" }).click();
  const dialog = page.getByRole("dialog", { name: "Export Survival SMP" });
  // Running Minecraft keeps running, with saving paused.
  await expect(dialog).toContainText("Raptr pauses saving while it copies the files");
  const download = page.waitForEvent("download");
  await dialog.getByRole("button", { name: /^Export/ }).click();
  // WebKit on Linux swaps the space for an underscore in what it saves.
  expect((await download).suggestedFilename()).toMatch(/^Survival[ _]SMP\.zip$/);
  await expect(dialog).toContainText("Exported");
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).toBeHidden();
  // The export isn't one of the Files tab's transfers.
  await page.goto("/#/servers/smp/files");
  await expect(page.getByText("Survival SMP.zip")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("export from Settings says when a server must be stopped first", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/valheim/console");
  await page.getByRole("main").getByRole("button", { name: "Start", exact: true }).click();
  await expect(
    page.getByRole("main").getByRole("button", { name: "Stop", exact: true }),
  ).toBeVisible({ timeout: 10_000 });
  await page.goto("/#/servers/valheim/settings");
  await page.getByRole("button", { name: "Export…" }).click();
  const dialog = page.getByRole("dialog", { name: "Export Vikings" });
  await expect(dialog).toContainText("Stop the server first");
  await expect(dialog.getByRole("button", { name: /^Export/ })).toBeDisabled();
  expect(errors).toEqual([]);
});

test("share a log from the console: see what's sent, then the link", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/smp/console");
  await page.getByRole("button", { name: "Share log" }).click();
  const dialog = page.getByRole("dialog", { name: "Share the log" });
  const shown = dialog.getByRole("region", { name: "The log as it would be shared" });
  await expect(shown).not.toContainText("Reading the log…");
  await expect(dialog).toContainText("What's sent:");
  await expect(dialog).toContainText("IP addresses");
  await dialog.getByLabel("How much").selectOption("200");
  await dialog.getByRole("button", { name: "Upload to mclo.gs" }).click();
  const done = page.getByRole("dialog", { name: "The log is on mclo.gs" });
  await expect(done.getByLabel("Link to the log")).toHaveValue(/^https:\/\/mclo\.gs\//);
  await done.getByRole("button", { name: "Done" }).click();
  await expect(done).toBeHidden();
  expect(errors).toEqual([]);
});

test("a crash's explanation offers to share the log", async ({ page }) => {
  await page.goto("/#/servers/kuma/console");
  const alert = page.getByRole("alert").filter({ hasText: /port/ });
  await alert.getByRole("button", { name: "Share log" }).click();
  await expect(page.getByRole("dialog", { name: "Share the log" })).toBeVisible();
});
