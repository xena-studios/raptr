import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { localImages, settled } from "./settle.ts";

// Player heads from a local image: no outside server in any flow.
test.beforeEach(({ page }) => localImages(page));

/** Every console error on the page, so a flow fails on one. */
function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  return errors;
}

/**
 * Opens one of Survival SMP's pages once it has settled. The fake engine is still starting
 * it when a page opens; once it runs, its power buttons change (Start becomes Stop and
 * Restart) and its update check answers, which puts "Update ready" with the header's
 * actions. Wait for that, so a flow doesn't start on a page that's still changing.
 */
async function openSmp(page: Page, path: string) {
  await page.goto(`/#/servers/smp/${path}`);
  await expect(
    page.getByRole("main").getByRole("button", { name: "Update ready", exact: true }),
  ).toBeVisible({
    timeout: 10_000,
  });
}

/**
 * The open file's lines in the editor, once Monaco shows them. Monaco is a multi-megabyte
 * chunk loaded the first time a page opens a file: the dev server builds it and the
 * browser compiles it then, which on a busy machine (CI, or many workers) takes longer
 * than an assertion's usual 5 s. So wait for the editor itself, not for what's in it.
 */
async function editorLines(page: Page) {
  const lines = page.locator(".monaco-editor .view-lines");
  await expect(lines).toHaveText(/\S/, { timeout: 15_000 });
  return lines;
}

/** Opens a file from the folder's list, and waits for the editor. */
async function openFile(page: Page, name: string) {
  await page.getByRole("grid").getByText(name, { exact: true }).click();
  return editorLines(page);
}

test("the overview lists the servers", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/");
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: /^This (Mac|PC)$/ }),
  ).toBeVisible();
  await expect(
    page.getByRole("navigation", { name: "Servers" }).getByText("Survival SMP"),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("group servers from the sidebar's right-click menu", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  // The fake engine starts with Uptime Kuma in a "Tools" group.
  await expect(nav.getByRole("button", { name: /Tools/ })).toBeVisible();
  // Survival SMP is still starting when the page opens. Once it's running the menu's
  // power items change (Force stop becomes Stop and Restart), which moves "Move to group"
  // out from under the pointer and closes its submenu; so open the menu after that.
  await expect(nav.getByRole("link", { name: /Survival SMP/ })).toContainText("Running");

  await nav.getByText("Survival SMP").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Move to group" }).click();
  await page.getByRole("menuitem", { name: "New group…" }).click();
  await page.getByLabel("Group name").fill("Friends");
  await page.getByRole("button", { name: "Make group" }).click();
  const friends = nav.getByRole("button", { name: /Friends/ });
  await expect(friends).toHaveAttribute("aria-expanded", "true");

  // Folding it hides its servers; it stays folded.
  await friends.click();
  await expect(friends).toHaveAttribute("aria-expanded", "false");
  await expect(nav.getByText("Survival SMP")).toBeHidden();
  await friends.click();
  await expect(nav.getByText("Survival SMP")).toBeVisible();

  // Rename the group from its own menu.
  await friends.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Rename group…" }).click();
  await page.getByLabel("Group name").fill("Crew");
  await page.getByRole("button", { name: "Rename" }).click();
  await expect(nav.getByRole("button", { name: /Crew/ })).toBeVisible();
  expect(errors).toEqual([]);
});

test("a menu-bar command that opened the window is carried out", async ({ page }) => {
  // The desktop app opens a closed window at ?menu=<command> (menu.rs).
  await page.goto("/?menu=new#/");
  await page.waitForURL(/#\/new/);
  // Taken out of the address, so a reload doesn't do it again.
  expect(new URL(page.url()).search).toBe("");
});

test("hide the sidebar, and go back and forward", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/");
  const nav = page.getByRole("navigation", { name: "Servers" });
  await nav.getByText("Vikings").click();
  await page.waitForURL(/servers\/valheim/);
  await page.getByRole("button", { name: "Back" }).click();
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: /^This (Mac|PC)$/ }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Forward" }).click();
  await page.waitForURL(/servers\/valheim/);
  await expect(page.getByRole("button", { name: "Forward" })).toBeDisabled();

  await page.getByRole("button", { name: "Hide the sidebar" }).click();
  await expect(nav).toBeHidden();
  await page.getByRole("button", { name: "Show the sidebar" }).click();
  await expect(nav).toBeVisible();
  expect(errors).toEqual([]);
});

test("settings open over the screen you're on, and close back to it", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/valheim/console");
  await page.getByRole("button", { name: "Settings" }).click();
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Appearance" }).click();
  await expect(dialog.getByRole("heading", { name: /Appearance/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(page).toHaveURL(/servers\/valheim\/console$/);
  expect(errors).toEqual([]);
});

test("make a server from the library", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/new");
  await page.getByRole("button", { name: /^Paper/ }).click();
  await page.getByLabel("Name").fill("Weekend");
  const make = page.getByRole("button", { name: "Make the server" });
  await expect(make).toBeDisabled();
  await page.getByRole("checkbox").last().click();
  await make.click();
  await page.waitForURL(/servers\/weekend\/console/);
  // In the page, not the "Weekend is installing" toast (a heading too).
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: "Weekend", exact: true }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("survival with friends asks who can join, and says when nobody can", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/new");
  await page.getByRole("button", { name: /^Survival with friends/ }).click();
  const who = page.getByRole("group", { name: "Who can join" });
  await who.getByLabel("Your Minecraft name").fill("Steve");
  await who.getByLabel("Friends").fill("Alex, not-a-name");
  await page.getByRole("checkbox").last().click();
  const make = page.getByRole("button", { name: "Make the server" });
  await expect(who.getByText("not-a-name isn't a Minecraft name")).toBeVisible();
  await expect(make).toBeDisabled();
  await who.getByLabel("Friends").fill("Alex");
  await make.click();
  await page.waitForURL(/servers\/survival-with-friends\/console/);
  // Both are on the whitelist, Steve as an operator: nobody is locked out.
  await page.goto("/#/servers/survival-with-friends/players");
  const people = page.getByRole("list").filter({ hasText: "Alex" });
  await expect(people.getByText("Steve")).toBeVisible();
  await expect(page.getByText("Nobody can join yet.")).toHaveCount(0);

  // Made without names: the whitelist stays on, and both tabs say so with a way out.
  await page.goto("/#/new");
  await page.getByRole("button", { name: /^Survival with friends/ }).click();
  await page.getByRole("textbox", { name: "Name", exact: true }).fill("Locked");
  // The owner's name was remembered from last time.
  await expect(who.getByLabel("Your Minecraft name")).toHaveValue("Steve");
  await who.getByLabel("Your Minecraft name").fill("");
  await page.getByRole("checkbox").last().click();
  await make.click();
  await page.waitForURL(/servers\/locked\/console/);
  await page.goto("/#/servers/locked/network");
  const alert = page.getByRole("alert").filter({ hasText: "Nobody can join yet." });
  await expect(alert).toBeVisible();
  await alert.getByRole("link", { name: "Add players" }).click();
  await page.waitForURL(/servers\/locked\/players/);
  await page
    .getByRole("alert")
    .filter({ hasText: "Nobody can join yet." })
    .getByRole("button", { name: "Add players" })
    .click();
  await page.getByLabel("Name", { exact: true }).fill("Alex");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByText("Nobody can join yet.")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a game's yes/no settings are switches when making a server", async ({ page }) => {
  await page.goto("/#/new");
  await page.getByRole("button").filter({ hasText: "The Viking survival game" }).click();
  const listed = page.getByRole("checkbox", { name: /List publicly/ });
  await expect(listed).toBeChecked();
  await listed.click();
  await expect(listed).not.toBeChecked();
});

test("ready-made setups include other games", async ({ page }) => {
  await page.goto("/#/new");
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Ready-made", exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /^Valheim with friends/ })).toBeVisible();
  await page.getByRole("button", { name: /^Valheim with friends/ }).click();
  await expect(page.getByRole("textbox", { name: "Name", exact: true })).toHaveValue(
    "Valheim with friends",
  );
});

test("find, add and remove a game's mods", async ({ page }) => {
  await page.goto("/#/servers/valheim/mods");
  await page.getByRole("textbox", { name: "Search mods" }).fill("loot");
  const hit = page.getByRole("listitem").filter({ hasText: "EpicLoot" });
  await hit.getByRole("button", { name: "Install" }).click();
  const installed = page.getByRole("button", { name: "Remove EpicLoot" });
  await expect(installed).toBeVisible();
  await expect(hit.getByRole("button", { name: "Installed" })).toBeDisabled();
  await installed.click();
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(installed).toHaveCount(0);
});

test("another game's worlds: switch, make and delete", async ({ page }) => {
  await page.goto("/#/servers/terraria/worlds");
  const hardmode = page.getByRole("listitem").filter({ hasText: "Hardmode" });
  await hardmode.getByRole("button", { name: "Play this" }).click();
  await expect(hardmode.getByText("Playing")).toBeVisible();
  await page.getByRole("textbox", { name: "New world's name" }).fill("Fresh");
  await page.getByRole("button", { name: "Make it" }).click();
  await expect(page.getByText(/It plays Fresh, which it makes at its next start/)).toBeVisible();
  const world = page.getByRole("listitem").filter({ hasText: /^World/ });
  await world.getByRole("button", { name: "Delete World" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("button", { name: "Delete World" })).toHaveCount(0);
});

test("start and stop from the server page", async ({ page }) => {
  await page.goto("/#/servers/valheim/console");
  // The sidebar says the state too, and the console has a Start button of its own once it
  // loads: use the server's header.
  const header = page.getByRole("main").locator("header").first();
  await header.getByRole("button", { name: "Start", exact: true }).click();
  await expect(header.getByText("Running", { exact: true })).toBeVisible({ timeout: 10_000 });
  // Nobody's playing, so it stops without asking.
  await header.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(header.getByText("Stopped", { exact: true })).toBeVisible({ timeout: 10_000 });
});

test("a crash explains itself", async ({ page }) => {
  await page.goto("/#/servers/kuma/console");
  await expect(page.getByRole("alert")).toContainText("The port is already in use");
  await expect(page.getByRole("button", { name: "Ask AI" })).toBeVisible();
});

test("any game's config files show, with what Raptr writes", async ({ page }) => {
  await page.goto("/#/servers/terraria/config");
  const row = page.getByRole("listitem").filter({ hasText: "serverconfig.txt" });
  await expect(row).toContainText("Raptr writes 3 keys here before each start");
  await expect(row).toContainText("World name");
  await row.getByRole("button", { name: "Edit" }).click();
  // The Files tab opens it in the editor (and takes `?file=` back out of the address once
  // it has, so check what's open rather than the address).
  await expect(page).toHaveURL(/\/files/);
  await expect(page.getByRole("navigation", { name: "Where you are" })).toContainText(
    "serverconfig.txt",
  );
});

test("a Steam game's backups say what they leave out", async ({ page }) => {
  await page.goto("/#/servers/valheim/backups");
  await expect(page.getByText(/They leave out Valheim's own files/)).toBeVisible();
  await expect(page.getByText(/valheim_server_Data, steamcmd, steamapps/)).toBeVisible();
});

test("a game without console commands says so", async ({ page }) => {
  await page.goto("/#/servers/valheim/console");
  await expect(page.getByRole("textbox", { name: "Command" })).toHaveAttribute(
    "placeholder",
    /takes no console commands/,
  );
});

test("save a schedule", async ({ page }) => {
  await openSmp(page, "schedules");
  await page.getByRole("button", { name: /New schedule/ }).click();
  await page.getByRole("button", { name: /Start from scratch/ }).click();
  await page.getByLabel("Name").fill("Hourly backup");
  await page.getByRole("button", { name: "Every so often" }).click();
  await page.getByLabel("Every", { exact: true }).selectOption("60");
  await expect(page.getByText("Every hour", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Add a step" }).click();
  await page.getByRole("button", { name: /^Back up/ }).click();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByRole("listitem").filter({ hasText: "Hourly backup" })).toBeVisible();
});

test("schedules: start from a ready-made one, cron, and an event", async ({ page }) => {
  const errors = watchErrors(page);
  // A server with none shows the ready-made ones straight away.
  await page.goto("/#/servers/valheim/schedules");
  await page.getByRole("button", { name: /Back up every 6 hours/ }).click();
  await expect(page.getByText(/Every 6 hours/).first()).toBeVisible();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(
    page.getByRole("listitem").filter({ hasText: "Back up every 6 hours" }),
  ).toBeVisible();
  await expect(page.getByRole("region", { name: "The week ahead" })).toBeVisible();

  // A cron timing: a wrong one says so, an example fixes it and shows the next runs.
  await openSmp(page, "schedules");
  await page.getByRole("button", { name: /New schedule/ }).click();
  await page.getByRole("button", { name: /Restart every night/ }).click();
  await page.getByRole("button", { name: "Cron", exact: true }).click();
  await page.getByLabel("Cron expression").fill("every tuesday");
  await expect(page.getByText(/isn't a cron expression/)).toBeVisible();
  await page.getByRole("button", { name: "4:30 AM on weekdays" }).click();
  await expect(page.getByText("Next:")).toBeVisible();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(
    page.getByRole("listitem").filter({ hasText: "Custom: 30 4 * * 1-5" }),
  ).toBeVisible();

  // Set off by the server starting.
  await page.getByRole("button", { name: /New schedule/ }).click();
  await page.getByRole("button", { name: /Run commands after it starts/ }).click();
  await expect(page.getByRole("button", { name: /It starts/ })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByRole("region", { name: "The week ahead" })).toContainText(
    "When the server starts",
  );
  // A failed run says why.
  await expect(page.getByText(/Stopped at step 1/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("change an existing schedule", async ({ page }) => {
  await openSmp(page, "schedules");
  await page.getByRole("button", { name: /^Nightly restart/ }).click();
  await page.getByLabel("Name").fill("Nightly restart at five");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(
    page.getByRole("listitem").filter({ hasText: "Nightly restart at five" }),
  ).toBeVisible();
});

test("add-ons: browse, read a page, install", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "addons");
  // Installed, with its icon and an update waiting.
  const essentials = page.getByRole("listitem").filter({ hasText: "EssentialsX" }).first();
  await expect(essentials.locator("img")).toBeVisible();
  await expect(essentials.getByRole("button", { name: "Update to 5.4.2" })).toBeVisible();

  // Browse by category.
  await page.getByRole("button", { name: "Management", exact: true }).click();
  await expect(page.getByRole("link", { name: "LuckPerms" })).toBeVisible();
  await expect(page.getByRole("link", { name: "WorldEdit" })).toHaveCount(0);

  // Its page: the description, safely; the gallery; the versions.
  await page.getByRole("link", { name: "LuckPerms" }).click();
  await expect(
    page.getByRole("main").getByRole("heading", { name: "LuckPerms", level: 1, exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Permissions, made simple" }),
  ).toBeVisible();
  await expect(page.getByRole("cell", { name: "Opens the web editor" })).toBeVisible();
  expect(
    await page.evaluate(() => (window as { __addonScriptRan?: boolean }).__addonScriptRan),
  ).toBe(undefined);
  await expect(page.getByRole("link", { name: "the wiki" })).toHaveAttribute("target", "_blank");
  await page.getByRole("tab", { name: /Gallery/ }).click();
  await page.getByRole("button", { name: /The web editor/ }).click();
  await expect(page.getByRole("dialog")).toContainText("The web editor");
  await page.getByRole("button", { name: "Next picture" }).click();
  await expect(page.getByRole("dialog")).toContainText("Groups and tracks");
  await page.keyboard.press("Escape");
  await page.getByRole("tab", { name: /Versions/ }).click();
  await expect(page.getByText("Fixes a rare crash on start.")).toBeVisible();

  await page.getByRole("button", { name: "Install plugin" }).click();
  await expect(page.getByText("Installed", { exact: true })).toBeVisible();
  await page.getByRole("link", { name: "Plugins" }).click();
  await expect(page.getByRole("listitem").filter({ hasText: "LuckPerms" }).first()).toBeVisible();
  expect(errors).toEqual([]);
});

test("add-ons: what one needs comes with it, and one that doesn't fit says so", async ({
  page,
}) => {
  await openSmp(page, "addons/essentialsx-chat?kind=plugin");
  await expect(page.getByText("Needs", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: /EssentialsX installed/ })).toBeVisible();
  await page.getByRole("button", { name: "Install plugin" }).click();
  await expect(
    page.getByText(/EssentialsX Chat installed.*It loads at the next start\./),
  ).toBeVisible();

  await openSmp(page, "addons/classic-map");
  await expect(page.getByText("No version fits this server's game version.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Install", exact: true })).toBeDisabled();
});

test("settings: memory advice, a taken port, the list message, a group", async ({ page }) => {
  const errors = watchErrors(page);
  // Game settings need the server stopped.
  await openSmp(page, "settings");
  await expect(page.getByText("Stop the server to change these.")).toBeVisible();
  // Once people are playing, stopping asks first.
  await expect(
    page.getByRole("navigation", { name: "Servers" }).getByText(/Running\s*[12]\/20/),
  ).toBeVisible({ timeout: 10_000 });
  await page.getByRole("button", { name: "Stop it" }).click();
  const ask = page.getByRole("dialog");
  await expect(ask).toContainText(/playing\. Stop anyway\?/);
  await ask.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByText("Stop the server to change these.")).toHaveCount(0, {
    timeout: 10_000,
  });

  // Memory: advice from this computer, and a warning when it's too much.
  await expect(page.getByText(/Raptr suggests 4 GB/)).toBeVisible();
  const memory = page.getByRole("slider", { name: "Memory" });
  await memory.fill("14336");
  await expect(page.getByText(/it may slow down or crash/)).toBeVisible();
  await page.getByRole("button", { name: "Default" }).first().click();
  await expect(page.getByRole("status")).toContainText("1 change not saved");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Saved. It applies at the next start.")).toBeVisible();

  // A port another app has: it says so and offers a free one.
  const port = page.getByRole("spinbutton", { name: "Port" });
  await port.fill("8080");
  await expect(page.getByText(/In use by another app/)).toBeVisible();
  await page.getByRole("button", { name: "Use 8081" }).click();
  await expect(port).toHaveValue("8081");
  await expect(page.getByText("Free on this computer.")).toBeVisible();
  await page.getByRole("button", { name: "Undo" }).click();

  // The list message, with colour, previewed as the game shows it.
  await page.getByRole("textbox", { name: "First line" }).fill("Welcome to ");
  await page.getByRole("button", { name: "Colour 6" }).click();
  await expect(page.getByRole("textbox", { name: "First line" })).toBeFocused();
  await page.keyboard.type("Survival");
  await expect(page.getByRole("textbox", { name: "First line" })).toHaveValue(
    "Welcome to §6Survival",
  );
  await expect(
    page.getByRole("figure", { name: "Preview" }).getByText("Survival", { exact: true }),
  ).toHaveCSS("color", "rgb(255, 170, 0)");

  // A new sidebar group.
  await page.getByRole("combobox", { name: "Group" }).selectOption({ label: "New group…" });
  await page.getByRole("textbox", { name: "New group" }).fill("Friends");
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("navigation").getByText("Friends")).toBeVisible();
  expect(errors).toEqual([]);
});

test("edit and save a file", async ({ page }) => {
  await openSmp(page, "files");
  const lines = await openFile(page, "server.properties");
  await lines.click();
  // A line of its own, with Enter before the text: Enter after it would take whatever
  // word Monaco suggests by then.
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await page.keyboard.type("# edited");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved server.properties")).toBeVisible();
});

/** Last time's unsaved changes to server.properties, based on the file as of `base`. */
async function seedDraft(page: Page, base: string) {
  await page.addInitScript((base) => {
    // Only on the first load: the app rewrites it as it goes.
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("raptr.files", JSON.stringify({ autoSave: true }));
    localStorage.setItem(
      "raptr.draft:smp:server.properties",
      JSON.stringify({ text: "# from last time\nmotd=Old draft\n", at: Date.now(), base }),
    );
  }, base);
}

test("files: last time's changes come back, unsaved until looked at, and can be dropped", async ({
  page,
}) => {
  const errors = watchErrors(page);
  // Based on the file as it is (the fake engine's files date from 2026-12-07 10:00).
  await seedDraft(page, "2026-12-07T10:00:00.000Z");
  await openSmp(page, "files");
  const lines = await openFile(page, "server.properties");
  await expect(page.getByText("Your unsaved changes from last time are back.")).toBeVisible();
  await expect(lines).toContainText("Old draft");
  await expect(page.getByText(/changed on disk/)).toHaveCount(0);
  // Auto-save is on, but a draft nobody has looked at isn't saved by itself.
  await page.waitForTimeout(2000);
  await expect(page.getByText("Unsaved", { exact: true })).toBeVisible();

  // Dropped: the file as it is, and nothing left to bring back.
  await page.getByRole("button", { name: "Discard them" }).click();
  await expect(lines).not.toContainText("Old draft");
  await expect(lines).toContainText("accepts-transfers=false");
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Close the file" }).click();
  await openFile(page, "server.properties");
  await expect(lines).toContainText("accepts-transfers=false");
  await expect(page.getByText("Your unsaved changes from last time are back.")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("files: the last keys typed are kept when the page changes straight away", async ({
  page,
}) => {
  await openSmp(page, "files");
  await (await openFile(page, "server.properties")).click();
  // On a line of its own, and no Enter after it: Enter would take whatever word Monaco
  // suggests by then (on a slow machine "now" became "network").
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await page.keyboard.type("# typed just now");
  await page.getByRole("link", { name: "Console" }).click();
  await expect(page.locator(".xterm")).toBeVisible();
  await page.getByRole("link", { name: "Files" }).click();
  const lines = await openFile(page, "server.properties");
  await expect(page.getByText("Your unsaved changes from last time are back.")).toBeVisible();
  await expect(lines).toContainText("# typed just now");
});

test("files: last time's changes to a file that changed since are a conflict", async ({ page }) => {
  // Based on an older version of the file.
  await seedDraft(page, "2026-12-01T10:00:00.000Z");
  await openSmp(page, "files");
  const lines = await openFile(page, "server.properties");
  await expect(page.getByText("Your unsaved changes from last time are back.")).toBeVisible();
  await expect(page.getByText(/changed on disk since these changes were made/)).toBeVisible();
  // Saving by hand doesn't overwrite the newer file either.
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Saved server.properties")).toHaveCount(0);
  await page.getByRole("button", { name: "Load theirs" }).click();
  await expect(lines).not.toContainText("Old draft");
  await expect(page.getByText(/changed on disk/)).toHaveCount(0);
});

test("files: preview an image, download from a link, check an SFTP host", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "files");
  const grid = page.getByRole("grid");

  await grid.getByText("server-icon.png", { exact: true }).click();
  await expect(page.getByRole("img", { name: "server-icon.png" })).toBeVisible();
  await page.getByRole("button", { name: "Close the file" }).click();

  await page.getByRole("button", { name: "New" }).click();
  await page.getByRole("menuitem", { name: "Download from a link…" }).click();
  await page.getByLabel("Address").fill("https://example.com/files/Geyser.jar");
  await expect(page.getByLabel("Save as")).toHaveValue("Geyser.jar");
  await page.getByRole("button", { name: "Download", exact: true }).click();
  await expect(page.getByText("Downloaded", { exact: false }).first()).toBeVisible({
    timeout: 10_000,
  });
  await expect(grid.getByText("Geyser.jar", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "New" }).click();
  await page.getByRole("menuitem", { name: "Copy from another server (SFTP)…" }).click();
  await page.getByLabel("Host").fill("play.example.com");
  await page.getByRole("button", { name: "Check the server" }).click();
  await expect(page.getByText(/SHA256:/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("editing keeps what was saved: save twice, reopen, both are there", async ({ page }) => {
  await openSmp(page, "files");
  const lines = await openFile(page, "bukkit.yml");
  await lines.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("\n# first");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved bukkit.yml")).toBeVisible();
  await expect(lines).toContainText("# first");
  await lines.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("\n# second");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(lines).toContainText("# second");
  await expect(page.getByText("Saved", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Close the file" }).click();
  await openFile(page, "bukkit.yml");
  await expect(lines).toContainText("# first");
  await expect(lines).toContainText("# second");
});

test("backups: back up with a note, see it copied, browse it, delete it here only", async ({
  page,
}) => {
  const errors = watchErrors(page);
  await openSmp(page, "backups");
  await page.getByRole("button", { name: "More ways to back up" }).click();
  await page.getByRole("menuitem", { name: "Back up with a note…" }).click();
  await page.getByLabel("Note", { exact: true }).fill("Before the big build");
  await page.getByRole("button", { name: "Back up", exact: true }).click();
  const row = page.getByRole("listitem").filter({ hasText: "Before the big build" });
  await expect(row).toBeVisible();
  // It's copied to Backblaze in the background, then says where it is.
  await expect(page.getByText(/Copying…/)).toBeVisible();
  await expect(row.getByText("Backblaze B2")).toBeVisible({ timeout: 10_000 });

  // Browse it: the server is running, so files can be chosen but not put back.
  await row.getByRole("button", { name: "Files" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "world", exact: true }).click();
  await expect(dialog.getByText("level.dat")).toBeVisible();
  await dialog.getByRole("checkbox", { name: "Choose level.dat" }).click();
  await expect(dialog.getByRole("button", { name: "Put back" })).toBeDisabled();
  await dialog.getByRole("button", { name: "Close" }).first().click();

  // Delete it from this computer only: the copy stays at Backblaze.
  await row.getByRole("button", { name: /^More for the backup/ }).click();
  await page.getByRole("menuitem", { name: "Delete…" }).click();
  const confirm = page.getByRole("dialog");
  await confirm.getByText("Backblaze B2").click();
  await confirm.getByRole("button", { name: "Delete from This computer" }).click();
  await expect(row.getByText("This computer")).toBeHidden();
  await expect(row.getByText("Backblaze B2")).toBeVisible();
  expect(errors).toEqual([]);
});

test("backups: how often is one setting, the same on every page, and off is off", async ({
  page,
}) => {
  const errors = watchErrors(page);
  const card = () => page.getByRole("link", { name: /^Backups ./ });
  await openSmp(page, "settings");
  await expect(card()).toContainText("Every 6 hours");

  await openSmp(page, "backups");
  await expect(page.getByText(/Automatic every 6 hours/)).toBeVisible();
  const dialog = page.getByRole("dialog", { name: "Automatic backups" });
  await page.getByRole("button", { name: "Schedule", exact: true }).click();
  await dialog.getByLabel("Hours between backups").selectOption("12");
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText(/Automatic every 12 hours/)).toBeVisible();

  // It's the server's "Automatic backup" schedule: changed, not added to.
  await openSmp(page, "schedules");
  await expect(page.getByRole("listitem").filter({ hasText: "Automatic backup" })).toHaveCount(1);
  await openSmp(page, "settings");
  await expect(card()).toContainText("Every 12 hours");

  // Off removes it.
  await openSmp(page, "backups");
  await page.getByRole("button", { name: "Schedule", exact: true }).click();
  await dialog.getByRole("switch", { name: "Back up automatically" }).click();
  await dialog.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Automatic backups are off.")).toBeVisible();
  await openSmp(page, "schedules");
  await expect(page.getByRole("listitem").filter({ hasText: "Automatic backup" })).toHaveCount(0);
  await openSmp(page, "settings");
  await expect(card()).toContainText("Automatic backups off");
  expect(errors).toEqual([]);
});

test("backups: add a destination, which checks it first, and copy to it", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "backups");
  await page.getByRole("button", { name: /Add a destination/ }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: /Cloudflare R2/ }).click();
  await dialog.getByLabel("Account ID", { exact: true }).fill("0123456789abcdef0123456789abcdef");
  await dialog.getByLabel("Bucket", { exact: true }).fill("minecraft");
  await dialog.getByLabel("Access Key ID", { exact: true }).fill("wrong");
  await dialog.getByLabel("Secret Access Key", { exact: true }).fill("s3cret");
  await dialog.getByRole("button", { name: "Check it works" }).click();
  await expect(dialog.getByText(/The keys were refused/)).toBeVisible();
  await dialog.getByLabel("Access Key ID", { exact: true }).fill("a1b2c3");
  await dialog.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByText("Added Cloudflare R2")).toBeVisible();
  // This server copies there from now on: the newest backup goes now.
  await expect(page.getByText("Cloudflare R2", { exact: true }).first()).toBeVisible();

  // And it's listed in Settings, for every server.
  await page.goto("/#/servers/smp/backups?settings=backups");
  await expect(
    page.getByRole("dialog", { name: "Settings" }).getByText("Cloudflare R2", { exact: true }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("players: add someone, find them, ban and unban", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "players");
  await page.getByRole("button", { name: "Add a player" }).click();
  await page.getByLabel("Name", { exact: true }).fill("Herobrine");
  await page.getByText("Make them an operator").click();
  await page.getByRole("button", { name: "Add", exact: true }).click();
  const people = page.getByRole("list").filter({ hasText: "Herobrine" });
  await expect(people.getByText("Herobrine")).toBeVisible();

  await page.getByRole("tab", { name: /Operators/ }).click();
  await expect(people.getByText("Herobrine")).toBeVisible();
  // Only operators in the list (Alex is a player but not an operator). Alex may also be
  // in "Playing now" above, so look in the list only.
  await expect(people.getByText("Alex", { exact: true })).toBeHidden();

  await page.getByRole("button", { name: "Manage Herobrine" }).click();
  await page.getByRole("menuitem", { name: "Ban…" }).click();
  await page.getByRole("button", { name: "Ban", exact: true }).click();
  await page.getByRole("tab", { name: /Banned/ }).click();
  await expect(page.getByText("Herobrine", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Manage Herobrine" }).click();
  await page.getByRole("menuitem", { name: "Unban" }).click();
  await expect(page.getByText("Herobrine", { exact: true })).toBeHidden();
  expect(errors).toEqual([]);
});

test("worlds: pick a play style, change a world setting", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "worlds");
  await expect(
    page.getByRole("main").getByRole("heading", { name: "world", exact: true }),
  ).toBeVisible();
  const peaceful = page.getByRole("button", { name: /Peaceful/ });
  await peaceful.click();
  await expect(peaceful).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByLabel("Difficulty")).toHaveValue("peaceful");

  await page.getByLabel("Spawn protection").fill("0");
  await expect(page.getByText("1 change not saved")).toBeVisible();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("World settings saved")).toBeVisible();
  await expect(page.getByText("1 change not saved")).toBeHidden();
  expect(errors).toEqual([]);
});

test("config: answer the optimizer, adjust its plan, apply it", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "config");
  await page.getByRole("button", { name: "Tune it" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: /^Survival/ }).click();
  await dialog.getByRole("button", { name: /^10 to 30/ }).click();
  await dialog.getByRole("button", { name: /^A desktop/ }).click();
  await dialog.getByRole("button", { name: /^Some/ }).click();
  await dialog.getByRole("button", { name: /^Anyone/ }).click();
  await expect(dialog.getByRole("heading", { name: "Here's the plan" })).toBeVisible();

  // Every change says why; any can be given another value or left out.
  await expect(dialog.getByText("Simulation distance", { exact: true })).toBeVisible();
  await dialog.getByLabel("Simulation distance", { exact: true }).fill("7");
  await expect(dialog.getByText("yours")).toBeVisible();
  await dialog.getByRole("checkbox", { name: "Change Faster explosions" }).click();
  await dialog.getByRole("button", { name: /^Apply \d+ changes$/ }).click();
  await expect(page.getByText("Tuned", { exact: true })).toBeVisible();
  await expect(
    page.getByRole("main").getByRole("heading", { name: /Tuned for survival/ }),
  ).toBeVisible();

  // The files say so.
  await page.getByRole("link", { name: /spigot\.yml/ }).click();
  await expect(await editorLines(page)).toContainText("mob-spawn-range: 6");
  expect(errors).toEqual([]);
});

test("config: edit a setting, open a config file", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "config");
  await page.getByLabel("Find a setting").fill("most players");
  await page.getByLabel("Most players at once").fill("12");
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Settings saved")).toBeVisible();
  // Running, so it waits for a restart; the header says so.
  await expect(page.getByRole("button", { name: "Restart now" })).toBeVisible();
  await page.getByRole("link", { name: /bukkit\.yml/ }).click();
  await expect(page).toHaveURL(/\/files$/);
  await expect(await editorLines(page)).toContainText("spawn-limits");
  expect(errors).toEqual([]);
});

test("network: check the connection, fix it, set a domain", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "network");
  await expect(page.getByText("People join with")).toBeVisible();
  await expect(
    page.getByRole("main").locator("header").first().getByText("Running", { exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Check the connection" }).click();
  await expect(page.getByText("nobody outside can yet")).toBeVisible();
  // The router doesn't forward it: Raptr turns on automatic forwarding and forwards it now.
  await page.getByRole("button", { name: "Forward ports automatically" }).click();
  await expect(page.getByText("People can join from anywhere.")).toBeVisible();
  await page.getByText("Everything the router forwards").click();
  await expect(page.getByRole("cell", { name: /This computer · Survival SMP/ })).toBeVisible();

  await page.getByLabel("Domain").fill("mc.example.org");
  await page.getByRole("button", { name: "Save and check" }).click();
  await expect(page.getByText("_minecraft._tcp.mc.example.org")).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy mc.example.org" }).first()).toBeVisible();
  expect(errors).toEqual([]);
});

test("network: a taken port suggests a free one", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/valheim/network");
  const port = page.getByLabel("Game");
  await port.fill("25565");
  await expect(page.getByText("In use by Survival SMP")).toBeVisible();
  await page.getByRole("button", { name: "Use 25566" }).click();
  await expect(port).toHaveValue("25566");
  await expect(page.getByText("Free", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Save", exact: true }).click();
  await expect(page.getByText("Port changed")).toBeVisible();
  expect(errors).toEqual([]);
});

test("activity: the week, folded repeats, a crash's details, search", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "activity");
  await expect(page.getByText("Uptime", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: /Crashed: ran out of memory/ })).toBeVisible();
  await expect(page.getByText("Java heap space")).toBeVisible();
  const folded = page.getByRole("button", { name: /came and went/ }).first();
  await folded.click();
  await expect(folded).toHaveAttribute("aria-expanded", "true");

  await page.getByRole("button", { name: /^Players/ }).click();
  await expect(page.getByText("Ran Nightly restart").first()).toBeHidden();
  await page.getByRole("button", { name: /^All/ }).click();
  await page.getByLabel("Search the activity").fill("griefer");
  await expect(page.getByText("Banned Griefer42")).toBeVisible();
  await expect(page.getByText("Ran Nightly restart")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("databases: the host, its databases and settings", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/databases");
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Databases", exact: true }),
  ).toBeVisible();
  await expect(page.getByText(/MariaDB 11\.4 · port 13306 on this computer/)).toBeVisible();
  await page
    .getByRole("main")
    .getByRole("link", { name: /^MariaDB Running/ })
    .click();
  await expect(page.getByText("smp_luckperms", { exact: true }).first()).toBeVisible();
  await expect(page.getByRole("main").getByRole("link", { name: "Survival SMP" })).toBeVisible();
  await page.getByRole("button", { name: "Show logs" }).click();
  await expect(page.getByRole("log")).toContainText("ready for connections");
  expect(errors).toEqual([]);
});

test("databases: a server's linked database, with its variables", async ({ page }) => {
  await openSmp(page, "databases");
  const card = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Unlink smp_luckperms" }) });
  await expect(card.getByText("LuckPerms", { exact: true })).toBeVisible();
  await expect(card.getByRole("button", { name: "Copy LUCKPERMS_DB_HOST" })).toBeVisible();
  await expect(card.getByText("13306")).toBeVisible();
  await expect(page.getByText("Uses smp_luckperms")).toBeVisible();
});

test("databases: make one from a server, and show its password", async ({ page }) => {
  await openSmp(page, "databases");
  const name = page.getByRole("textbox", { name: "New database's name" });
  // The first installed plugin without a database of its own.
  await expect(name).toHaveValue("coreprotect");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  const card = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Unlink smp_coreprotect" }) });
  await expect(card.getByRole("button", { name: "Copy COREPROTECT_DB_PASSWORD" })).toBeVisible();
  await card.getByRole("button", { name: "Show password" }).click();
  await expect(card.locator("code")).toHaveText(/^[A-Za-z0-9]{32}$/);
  await card.getByRole("button", { name: "Hide" }).click();
  await expect(card.getByRole("button", { name: "Show password" })).toBeVisible();
});

test("databases: make a PostgreSQL one and a Valkey one from a server", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "databases");
  const name = page.getByRole("textbox", { name: "New database's name" });
  const engine = page.getByRole("combobox", { name: "Engine" });

  await engine.selectOption("postgres");
  await expect(page.getByText("Raptr sets up PostgreSQL the first time.")).toBeVisible();
  await name.fill("plan");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  const pg = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Unlink smp_plan" }) });
  await expect(pg.getByText("PostgreSQL", { exact: true }).first()).toBeVisible();
  await expect(pg.getByRole("button", { name: "Copy PLAN_DATABASE_URL" })).toBeVisible();
  await expect(pg.getByText("15432")).toBeVisible();

  await engine.selectOption("valkey");
  await expect(page.getByText("Raptr gives it a small Valkey host of its own.")).toBeVisible();
  await name.fill("cache");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  const vk = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Unlink smp_cache" }) });
  await expect(vk.getByRole("button", { name: "Copy CACHE_REDIS_URL" })).toBeVisible();
  await expect(vk.getByRole("button", { name: "Copy CACHE_REDIS_USER" })).toBeVisible();
  await expect(vk.getByText("16379")).toBeVisible();
  // One keyspace: no database name to copy.
  await expect(vk.getByRole("button", { name: "Copy the database" })).toHaveCount(0);

  // Each shows on the Databases page, Valkey's on a host of its own.
  await page.goto("/#/databases");
  await expect(page.getByText(/PostgreSQL 17 · port 15432 on this computer/)).toBeVisible();
  await expect(page.getByText(/Valkey 8\.1 · port 16379 on this computer/)).toBeVisible();
  await page
    .getByRole("main")
    .getByRole("link", { name: /^Valkey smp_cache/ })
    .click();
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Database", exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "New database", exact: true })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("databases: browse a table and edit a row by its primary key", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "databases");
  await page.getByRole("button", { name: "Browse smp_luckperms" }).click();
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: /smp_luckperms/ }),
  ).toBeVisible();
  const tables = page.getByRole("list", { name: "Tables" });
  await tables.getByRole("button", { name: /luckperms_players/ }).click();
  const grid = page.getByRole("table", { name: "Rows of luckperms_players" });
  await expect(grid.getByText("Notch", { exact: true })).toBeVisible();
  // NULL is set apart from the text "NULL".
  await expect(grid.getByText("NULL", { exact: true })).toHaveCount(2);

  await page.getByRole("button", { name: "Edit row 1" }).click();
  const dialog = page.getByRole("dialog", { name: "Edit row" });
  await dialog.getByRole("textbox", { name: /^username / }).fill("Notch_2");
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(grid.getByText("Notch_2", { exact: true })).toBeVisible();

  // Filtered.
  await page.getByRole("combobox", { name: "Filter column" }).selectOption("primary_group");
  await page.getByRole("combobox", { name: "How to compare" }).selectOption("is_null");
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await expect(grid.getByText("Dinnerbone", { exact: true })).toBeVisible();
  await expect(grid.getByText("jeb_", { exact: true })).toHaveCount(0);

  // Its structure; a table without a primary key isn't edited here.
  await page.getByRole("tab", { name: "Structure" }).click();
  await expect(page.getByRole("table", { name: "Indexes" })).toContainText(
    "luckperms_players_username",
  );
  await tables.getByRole("button", { name: /luckperms_actions/ }).click();
  await expect(page.getByText(/No primary key, so rows can't be edited here/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Edit row 1" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("databases: a read-only query refuses a write until changes are allowed", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/databases/mariadb/smp_luckperms");
  await page.getByRole("tab", { name: "SQL" }).click();
  const sql = page.getByRole("textbox", { name: "SQL" });
  await sql.fill("SELECT * FROM luckperms_players");
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(page.getByRole("table", { name: "Result of statement 1" })).toContainText("jeb_");

  await sql.fill("DELETE FROM luckperms_players");
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(page.getByRole("alert").filter({ hasText: "the query is read-only" })).toBeVisible();

  await page.getByRole("switch", { name: "Allow changes" }).click();
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Run" }).click();
  await expect(page.getByText(/Statement 1 · 1 row changed/)).toBeVisible();

  // A big result comes a page at a time.
  await page.getByRole("switch", { name: "Allow changes" }).click();
  await sql.fill("SELECT * FROM luckperms_actions");
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(page.getByText(/Statement 1 · 500 of 1,234 rows/)).toBeVisible();
  await page.getByRole("button", { name: "Load more rows" }).click();
  await expect(page.getByText(/Statement 1 · 1,000 of 1,234 rows/)).toBeVisible();
  await page.getByRole("button", { name: "Load more rows" }).click();
  await expect(page.getByText(/Statement 1 · 1,234 rows/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Load more rows" })).toHaveCount(0);
  await expect(page.getByRole("table", { name: "Result of statement 1" })).toContainText(
    "luckperms.test.1233",
  );

  // The running queries, one stopped.
  await page.getByRole("tab", { name: "Running queries" }).click();
  await page.getByRole("button", { name: "Kill query 41" }).click();
  await expect(page.getByRole("button", { name: "Kill query 41" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("databases: a read-only user, and browsing as it", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/databases/mariadb/smp_luckperms");
  await page.getByRole("button", { name: "Add read-only user" }).click();
  await expect(page.getByRole("button", { name: "Copy the user" }).first()).toBeVisible();
  await expect(page.getByText("smp_luckperms_ro", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Show password" }).click();
  await expect(page.locator("code")).toHaveText(/^[A-Za-z0-9]{32}$/);

  await page.getByText("As the read-only user").click();
  await page.getByRole("tab", { name: "SQL" }).click();
  await page.getByRole("textbox", { name: "SQL" }).fill("SELECT * FROM luckperms_players");
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(page.getByText(/as smp_luckperms_ro/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("databases: a Valkey database's keys", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "databases");
  await page.getByRole("combobox", { name: "Engine" }).selectOption("valkey");
  await page.getByRole("textbox", { name: "New database's name" }).fill("cache");
  await page.getByRole("button", { name: "New database", exact: true }).click();

  // Its data is exported as a Valkey snapshot, not SQL.
  await page.getByRole("button", { name: "Export smp_cache" }).click();
  const exporting = page.getByRole("dialog", { name: "Export smp_cache" });
  await expect(exporting).toContainText("saved as a .rdb snapshot");
  await exporting.getByLabel("Folder or file", { exact: true }).fill("/tmp/exports");
  await exporting.getByRole("button", { name: "Export", exact: true }).click();
  // In the list of jobs (the toast when it's done names the file too).
  const jobs = page.getByRole("list", { name: "Imports and exports" });
  await expect(jobs.getByText(/\/tmp\/exports\/smp_cache-.*\.rdb/)).toBeVisible();
  await expect(page.getByText("Exported smp_cache")).toBeVisible({ timeout: 10_000 });

  await page.getByRole("button", { name: "Browse smp_cache" }).click();

  const keys = page.getByRole("list", { name: "Keys" });
  await expect(keys.getByRole("button", { name: /player:Notch/ })).toBeVisible();
  await keys.getByRole("button", { name: /leaderboard/ }).click();
  await expect(page.getByRole("table", { name: "Items of leaderboard" })).toContainText("5400");

  // By pattern.
  await page.getByRole("textbox", { name: "Key pattern" }).fill("player:*");
  await page.getByRole("button", { name: "Find" }).click();
  await expect(keys.getByRole("button", { name: /leaderboard/ })).toHaveCount(0);

  // A new string key, then deleted.
  await page.getByRole("button", { name: "New key" }).click();
  const dialog = page.getByRole("dialog", { name: "New key" });
  await dialog.getByLabel("Key", { exact: true }).fill("player:Alex");
  await dialog.getByLabel("Value").fill('{"coins":1}');
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(page.locator("pre").getByText('{"coins":1}')).toBeVisible();
  await page.getByRole("button", { name: "Delete player:Alex" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await expect(keys.getByRole("button", { name: /player:Alex/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("databases: a new host picks its engine", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/databases");
  await page.getByRole("button", { name: "New database host" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Engine").selectOption("valkey");
  await expect(dialog.getByLabel("Memory")).toHaveValue("128");
  await dialog.getByLabel("Engine").selectOption("postgres");
  await expect(dialog.getByLabel("Memory")).toHaveValue("512");
  await dialog.getByRole("button", { name: "Make it" }).click();
  await expect(page.getByText(/PostgreSQL 17 · port 15432 on this computer/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("databases: update a host, move one to a newer version and go back", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/databases/mariadb");
  const version = page
    .locator("section")
    .filter({ has: page.getByRole("heading", { name: "Version", exact: true }) });
  await expect(version.getByText("Update available: 11.4.14")).toBeVisible();

  // Any update needs the servers using it stopped; a major move warns first.
  await version.getByRole("button", { name: "Update to 11.4.14" }).click();
  let dialog = page.getByRole("dialog", { name: "Update to 11.4.14?" });
  await expect(dialog).toContainText("Stop every server using MariaDB first");
  await expect(dialog).toContainText("goes back to 11.4.13 by itself");
  await dialog.getByRole("button", { name: "Update", exact: true }).click();
  await expect(page.getByText(/Stop Survival SMP first.*update it to/).first()).toBeVisible();
  await version.getByRole("button", { name: "Move to 11.8" }).click();
  dialog = page.getByRole("dialog", { name: "Move to MariaDB 11.8?" });
  await expect(dialog).toContainText("kept for 7 days");
  await dialog.getByRole("button", { name: "Move to 11.8" }).click();
  await expect(page.getByText(/Stop Survival SMP first.*move it to/).first()).toBeVisible();

  // With the SMP stopped, the update goes through.
  await openSmp(page, "console");
  const header = page.getByRole("main").locator("header").first();
  await expect(header.getByText("Running", { exact: true })).toBeVisible({ timeout: 10_000 });
  await header.getByRole("button", { name: "Stop", exact: true }).click();
  const stopAnyway = page.getByRole("dialog").getByRole("button", { name: "Stop", exact: true });
  const stopped = header.getByText("Stopped", { exact: true });
  await expect(stopped.or(stopAnyway)).toBeVisible({ timeout: 10_000 });
  if (await stopAnyway.isVisible()) await stopAnyway.click();
  await expect(stopped).toBeVisible({ timeout: 10_000 });
  await page.goto("/#/databases/mariadb");
  await version.getByRole("button", { name: "Update to 11.4.14" }).click();
  await page
    .getByRole("dialog", { name: "Update to 11.4.14?" })
    .getByRole("button", { name: "Update", exact: true })
    .click();
  await expect(version.getByText("Starting 11.4.14")).toBeVisible({ timeout: 10_000 });
  await expect(version.getByText("MariaDB updated from 11.4.13 to 11.4.14.")).toBeVisible({
    timeout: 10_000,
  });
  await expect(version.getByText("Update available")).toHaveCount(0);

  // A host no server uses moves, and goes back.
  await page.goto("/#/databases");
  await page.getByRole("button", { name: "New database host" }).click();
  dialog = page.getByRole("dialog");
  await dialog.getByLabel("Engine").selectOption("postgres");
  await dialog.getByRole("button", { name: "Make it" }).click();
  await expect(page.getByText(/PostgreSQL 17 · port 15432 on this computer/)).toBeVisible();
  await page.goto("/#/databases/postgres");
  await expect(version.getByText("PostgreSQL 17.12")).toBeVisible();
  await version.getByRole("button", { name: "Move to 18" }).click();
  await page
    .getByRole("dialog", { name: "Move to PostgreSQL 18?" })
    .getByRole("button", { name: "Move to 18" })
    .click();
  await expect(version.getByText(/moved from 17\.12 to 18\.7/)).toBeVisible({ timeout: 10_000 });
  await expect(version.getByText(/Its PostgreSQL 17 data is kept until/)).toBeVisible();
  await version.getByRole("button", { name: "Go back to 17" }).click();
  dialog = page.getByRole("dialog", { name: "Go back to PostgreSQL 17?" });
  await expect(dialog).toContainText("anything written on 18 since is lost");
  await dialog.getByRole("button", { name: "Go back", exact: true }).click();
  await expect(page.getByText(/back on 17\.12/).first()).toBeVisible();
  await expect(version.getByRole("button", { name: "Move to 18" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("databases: use one for CoreProtect, whose old data stays", async ({ page }) => {
  await openSmp(page, "databases");
  const plugins = page
    .locator("section")
    .filter({ has: page.getByRole("heading", { name: "Use for a plugin" }) });
  const row = (name: string) =>
    plugins.getByRole("listitem").filter({ has: page.getByText(name, { exact: true }) });
  const plan = row("Plan");
  await expect(plan.getByText("Raptr moves its data across")).toBeVisible();
  const cp = row("CoreProtect");
  await expect(cp.getByText("it starts empty in the database")).toBeVisible();
  await expect(cp.getByRole("link", { name: /How to move it/ })).toHaveAttribute(
    "href",
    /CoreProtect/,
  );
  await expect(row("LiteBans")).toBeVisible();

  await page.getByRole("button", { name: "New database", exact: true }).click();
  await expect(page.getByRole("button", { name: "Unlink smp_coreprotect" })).toBeVisible();
  await cp.getByRole("combobox", { name: "Database for CoreProtect" }).selectOption({
    label: "smp_coreprotect",
  });
  await cp.getByRole("button", { name: "Use it" }).click();
  const dialog = page.getByRole("dialog", { name: "Use smp_coreprotect for CoreProtect?" });
  await expect(dialog).toContainText("CoreProtect starts empty in the database");
  await dialog.getByRole("button", { name: "Use for CoreProtect" }).click();
  await expect(page.getByText(/Its old data stays in its own files/)).toBeVisible();
  await expect(cp.getByText("Uses smp_coreprotect")).toBeVisible();
});

test("databases: make a MySQL one and use it for a plugin that works with it", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "databases");
  const plugins = page
    .locator("section")
    .filter({ has: page.getByRole("heading", { name: "Use for a plugin" }) });
  const row = (name: string) =>
    plugins.getByRole("listitem").filter({ has: page.getByText(name, { exact: true }) });
  const name = page.getByRole("textbox", { name: "New database's name" });
  const engine = page.getByRole("combobox", { name: "Engine" });

  // Only PostgreSQL linked: CoreProtect says what it works with.
  await page.getByRole("button", { name: "Unlink smp_luckperms" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Unlink" }).click();
  await expect(page.getByRole("button", { name: "Unlink smp_luckperms" })).toHaveCount(0);
  await engine.selectOption("postgres");
  await name.fill("stats");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  await expect(page.getByRole("button", { name: "Unlink smp_stats" })).toBeVisible();
  await expect(
    row("CoreProtect").getByText("Works with MariaDB or MySQL databases. Make one above first."),
  ).toBeVisible();
  await expect(row("LiteBans").getByRole("button", { name: "Use smp_stats" })).toBeVisible();

  // A MySQL one: offered to both.
  await engine.selectOption("mysql");
  await expect(page.getByText("Raptr sets up MySQL the first time.")).toBeVisible();
  await name.fill("litebans");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  const card = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Unlink smp_litebans" }) });
  await expect(card.getByText("MySQL", { exact: true }).first()).toBeVisible();
  await expect(card.getByRole("button", { name: "Copy LITEBANS_DATABASE_URL" })).toBeVisible();
  await expect(card.getByText("14306")).toBeVisible();
  await expect(row("CoreProtect").getByRole("button", { name: "Use smp_litebans" })).toBeVisible();

  // The toasts sit over the plugins' buttons: wait for them to go.
  await page.mouse.move(0, 0);
  await expect(page.getByRole("region", { name: "Notifications" }).getByRole("dialog")).toHaveCount(
    0,
    { timeout: 10_000 },
  );
  const lb = row("LiteBans");
  await lb.getByRole("combobox", { name: "Database for LiteBans" }).selectOption({
    label: "smp_litebans",
  });
  await lb.getByRole("button", { name: "Use it" }).click();
  await page
    .getByRole("dialog", { name: "Use smp_litebans for LiteBans?" })
    .getByRole("button", { name: "Use for LiteBans" })
    .click();
  await expect(lb.getByText("Uses smp_litebans")).toBeVisible();

  // Its host, and how other computers connect to it: MySQL's own TLS form.
  await page.goto("/#/databases");
  await expect(page.getByText(/MySQL 8\.4 · port 14306 on this computer/)).toBeVisible();
  await page.goto("/#/databases/mysql");
  const access = page
    .locator("section")
    .filter({ has: page.getByRole("heading", { name: "Access from other computers" }) });
  await access.getByRole("button", { name: "Open to the local network…" }).click();
  await access.getByRole("button", { name: "Save" }).click();
  await page
    .getByRole("dialog", { name: /Let other computers connect to MySQL/ })
    .getByRole("button", { name: "Open it" })
    .click();
  await expect(
    access.getByText(/^mysql:\/\/smp_litebans@.+:34306\/smp_litebans\?ssl-mode=VERIFY_IDENTITY/),
  ).toBeVisible();
  const download = page.waitForEvent("download");
  await access.getByRole("button", { name: "Download CA certificate" }).click();
  expect((await download).suggestedFilename()).toBe("raptr-mysql-ca.pem");
  expect(errors).toEqual([]);
});

test("backups: restore one with its database, or without it", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "backups");
  // Restoring needs the server stopped (asking first if people are playing).
  const header = page.getByRole("main").locator("header").first();
  await expect(header.getByText("Running", { exact: true })).toBeVisible({ timeout: 10_000 });
  await header.getByRole("button", { name: "Stop", exact: true }).click();
  const stopAnyway = page.getByRole("dialog").getByRole("button", { name: "Stop", exact: true });
  const stopped = header.getByText("Stopped", { exact: true });
  await expect(stopped.or(stopAnyway)).toBeVisible({ timeout: 10_000 });
  if (await stopAnyway.isVisible()) await stopAnyway.click();
  await expect(stopped).toBeVisible({ timeout: 10_000 });

  // Backups say which databases they hold, and which they couldn't.
  await expect(page.getByText("Without smp_luckperms").first()).toBeVisible();
  const row = page.getByRole("listitem").filter({ hasText: "Before update to build 130" });
  await expect(row.getByText("With smp_luckperms")).toBeVisible();

  // Its database is ticked to start with; without it, only the files come back.
  await row.getByRole("button", { name: "Restore" }).click();
  let dialog = page.getByRole("dialog", { name: "Restore this backup?" });
  const box = dialog.getByRole("checkbox", { name: "smp_luckperms" });
  await expect(box).toBeChecked();
  await box.click();
  await expect(box).not.toBeChecked();
  await dialog.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByText("Restored", { exact: true })).toBeVisible();

  // With it.
  await row.getByRole("button", { name: "Restore" }).click();
  dialog = page.getByRole("dialog", { name: "Restore this backup?" });
  await expect(dialog.getByRole("checkbox", { name: "smp_luckperms" })).toBeChecked();
  await dialog.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByText("Restored, with its database")).toBeVisible();

  // Shared with another server: said, and not ticked to start with.
  await page.goto("/#/servers/valheim/databases");
  await page.getByRole("button", { name: "Link an existing one" }).click();
  await page.getByRole("combobox", { name: "Database" }).selectOption("mariadb/smp_luckperms");
  await page.getByRole("button", { name: "Link", exact: true }).click();
  await expect(page.getByRole("button", { name: "Unlink smp_luckperms" })).toBeVisible();
  await openSmp(page, "backups");
  await row.getByRole("button", { name: "Restore" }).click();
  dialog = page.getByRole("dialog", { name: "Restore this backup?" });
  await expect(dialog.getByText("Shared with Vikings")).toBeVisible();
  await expect(dialog.getByRole("checkbox", { name: "smp_luckperms" })).not.toBeChecked();
  await dialog.getByRole("button", { name: "Cancel" }).click();

  // And backups can leave the databases out.
  const include = page.getByRole("switch", { name: "Include its databases" });
  await expect(include).toBeChecked();
  await include.click();
  await expect(page.getByText("Backups hold the server's files only.")).toBeVisible();
  expect(errors).toEqual([]);
});

test("databases: export, import (and stop one), and restore a database", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/databases/mariadb");
  await page.getByRole("textbox", { name: "New database's name" }).fill("scratch");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  const card = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Delete scratch" }) });
  await expect(card).toBeVisible();

  // Export: in a browser there's no picker, so the folder is typed.
  await card.getByRole("button", { name: "Export scratch" }).click();
  let dialog = page.getByRole("dialog", { name: "Export scratch" });
  await dialog.getByLabel("Folder or file", { exact: true }).fill("/tmp/exports");
  await dialog.getByRole("button", { name: "Export", exact: true }).click();
  const jobs = card.getByRole("list", { name: "Imports and exports" });
  await expect(jobs.getByText(/\/tmp\/exports\/scratch-.*\.sql\.gz/)).toBeVisible();
  await expect(page.getByText("Exported scratch")).toBeVisible({ timeout: 10_000 });

  // Import, and stop it partway: the database is put back as it was.
  await card.getByRole("button", { name: "Import into scratch" }).click();
  dialog = page.getByRole("dialog", { name: "Import into scratch" });
  await expect(dialog).toContainText("if the file fails it's put back as it was");
  await dialog.getByLabel("File", { exact: true }).fill("/tmp/dump.sql.gz");
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  await expect(jobs.getByRole("progressbar", { name: "Import progress" })).toBeVisible();
  await jobs.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByText("Stopped the import")).toBeVisible({ timeout: 10_000 });
  await expect(jobs.getByText(/put back as it was/)).toBeVisible();

  // Restore it from one of its host's backups.
  await card.getByRole("button", { name: "Restore scratch" }).click();
  dialog = page.getByRole("dialog", { name: "Restore scratch" });
  await expect(dialog.getByText("MariaDB's own backup").first()).toBeVisible();
  await dialog.getByRole("button", { name: "Restore", exact: true }).click();
  await expect(page.getByText(/^Put scratch back as it was/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("databases: a host's health, live, its activity, alerts and checks", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/databases/mariadb");
  await expect(
    page.getByRole("main").getByRole("heading", { name: "Health", exact: true }),
  ).toBeVisible();
  await expect(page.getByText("Live while this page is open.")).toBeVisible();
  await expect(page.getByText(/^\d+ of 102$/)).toBeVisible();
  await expect(page.getByText(/^\d+ MB of 512 MB$/)).toBeVisible();
  await expect(page.getByText(/^170 GB of 460 GB$/)).toBeVisible();
  await expect(page.getByText(/^1 d 2 h$/)).toBeVisible();
  // Samples come as events while the page is open: CPU grows a line.
  const cpu = page
    .locator("div")
    .filter({ has: page.getByText("CPU", { exact: true }) })
    .last();
  await expect(cpu.locator("svg")).toBeVisible({ timeout: 10_000 });

  // Activity: starts, and the disk alert with its recovery.
  const activity = page.getByRole("list", { name: "MariaDB's activity" });
  await expect(activity.getByText(/nearly full: 900 MB free/)).toBeVisible();
  await expect(activity.getByText(/has room again/)).toBeVisible();

  // Stopped: no numbers, and the stop is in its activity.
  await page.getByRole("button", { name: "Stop MariaDB" }).click();
  await expect(page.getByText("Its numbers show while it runs.")).toBeVisible();
  await expect(page.getByText("Not running")).toBeVisible();
  await expect(activity.getByText("Stopped", { exact: true })).toBeVisible();

  // Each alert has its own switch, and the checks include the hosts.
  await page.goto("/#/?settings=alerts");
  await expect(page.getByRole("switch", { name: "When a scheduled backup fails" })).toBeVisible();
  await page.goto("/#/?settings=checks");
  await expect(page.getByText("MariaDB: data")).toBeVisible();
  await expect(page.getByText("Database passwords")).toBeVisible();
  expect(errors).toEqual([]);
});

test("change the theme", async ({ page }) => {
  await page.goto("/#/settings/appearance");
  await page.getByRole("button", { name: /Daylight/ }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await page.getByRole("button", { name: /High contrast/ }).click();
  await expect(page.locator("html")).toHaveAttribute("data-style", "high-contrast");
});

const SCREENS = [
  "/#/",
  "/#/new",
  "/#/servers/smp/console",
  "/#/servers/smp/files",
  "/#/servers/smp/players",
  "/#/servers/smp/worlds",
  "/#/servers/smp/config",
  "/#/servers/smp/backups",
  "/#/servers/smp/databases",
  "/#/databases",
  "/#/databases/mariadb",
  "/#/?settings=backups",
  "/#/servers/smp/schedules",
  "/#/servers/smp/addons",
  "/#/servers/smp/addons/luckperms",
  "/#/servers/smp/network",
  "/#/servers/smp/activity",
  "/#/servers/smp/settings",
  "/#/servers/kuma/console",
  "/#/new?mode=modpack",
  "/#/servers/terraria/config",
  "/#/servers/valheim/mods",
  "/#/servers/terraria/worlds",
  "/#/settings/general",
  "/#/settings/ai",
];

for (const scheme of ["dark", "light"] as const) {
  for (const url of SCREENS) {
    test(`no accessibility violations: ${url} (${scheme})`, async ({ page }) => {
      await page.emulateMedia({ colorScheme: scheme });
      await page.goto(url);
      // Survival SMP is still starting when its pages open. Measure it running, with its
      // header done changing (Restart on, and "Update ready" in once its update check
      // answers), not while a button fades in under the check.
      if (url.startsWith("/#/servers/smp/")) {
        const main = page.getByRole("main");
        await expect(main.getByRole("button", { name: "Restart", exact: true })).toBeEnabled({
          timeout: 10_000,
        });
        await expect(main.getByRole("button", { name: "Update ready", exact: true })).toBeVisible({
          timeout: 10_000,
        });
      }
      // The theme is applied (lib/theme.ts sets <html data-theme>) and painted: axe must
      // never measure the page before its colours are the scheme's.
      await expect(page.locator("html")).toHaveAttribute("data-theme", scheme);
      await page.waitForFunction((dark) => {
        // Through a canvas, so any colour syntax (oklch too) comes back as sRGB bytes.
        const ctx = document.createElement("canvas").getContext("2d");
        if (!ctx) return true;
        ctx.fillStyle = getComputedStyle(document.body).backgroundColor;
        ctx.fillRect(0, 0, 1, 1);
        const [r = 0, g = 0, b = 0] = ctx.getImageData(0, 0, 1, 1).data;
        const light = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255 > 0.5;
        return dark ? !light : light;
      }, scheme === "dark");
      // Loaded, fonts in, images drawn and transitions over before measuring contrast.
      await settled(page);
      // With a modal open (the settings popup), the page behind it is inert: check the
      // modal itself, not text seen through its translucent backdrop.
      const modal = (await page.locator('[role="dialog"]').count()) > 0;
      let builder = new AxeBuilder({ page });
      if (modal) builder = builder.include('[role="dialog"]');
      const results = await builder
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
        // xterm's hidden helper textarea and its measure element aren't for people.
        .exclude(".xterm-helper-textarea")
        .exclude(".xterm-accessibility")
        // A dialog's focus-trap sentinels (Base UI): invisible, and focus never rests there.
        .exclude("[data-base-ui-focus-guard]")
        .analyze();
      // With what axe measured (colours, sizes), so a failure says why.
      expect(
        results.violations.map(
          (v) =>
            `${v.id}: ${v.nodes.map((n) => `${n.target.join(" ")} ${n.html.slice(0, 160)} (${n.failureSummary?.replace(/\s+/g, " ") ?? ""})`).join(", ")}`,
        ),
      ).toEqual([]);
    });
  }
}

test("blueprints: link one, fill in a secret, see the changes and sync", async ({ page }) => {
  const errors = watchErrors(page);
  // Vikings is stopped, so a sync happens straight away.
  await page.goto("/#/servers/valheim/settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  await part.getByRole("button", { name: "Link a blueprint" }).click();

  const link = page.getByRole("dialog", { name: "Link a blueprint" });
  await link.getByLabel("Blueprint").fill("acme/servers");
  await link.getByRole("button", { name: "Find servers" }).click();
  await link.getByLabel("Which server is this?").selectOption("game");
  // Someone else's blueprint: not trusted unless you say so.
  await expect(link.getByRole("checkbox", { name: "I trust this blueprint" })).not.toBeChecked();
  await link.getByRole("button", { name: "Link", exact: true }).click();

  // The first sync's preview: it needs trust (the server runs on this computer) and a
  // secret before it can sync. It shows the console commands it runs once.
  let preview = page.getByRole("dialog", { name: "Changes from the blueprint" });
  await expect(preview).toContainText("Lower the view distance");
  await expect(preview.getByText("viaversion")).toBeVisible();
  await expect(preview).toContainText("Trust this blueprint to sync it");
  await expect(preview).toContainText("lp group default permission");
  await expect(preview.getByRole("button", { name: "Sync", exact: true })).toBeDisabled();
  await preview.getByRole("button", { name: "Cancel" }).click();

  // Trust it in the settings.
  await part.getByRole("switch", { name: "I trust this blueprint" }).click();
  await page
    .getByRole("dialog", { name: "Trust this blueprint?" })
    .getByRole("button", { name: "Trust it" })
    .click();
  await expect(part.getByRole("switch", { name: "I trust this blueprint" })).toBeChecked();

  // Fill it in from the settings, then check again.
  await expect(part).toContainText("acme/servers");
  await expect(part.getByText("Not synced yet")).toBeVisible();
  await part.getByLabel(/DB_PASSWORD/).fill("hunter2");
  await part.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved DB_PASSWORD")).toBeVisible();
  await expect(part.getByText("Made by Raptr")).toBeVisible();

  await part.getByRole("button", { name: "Check for changes" }).click();
  preview = page.getByRole("dialog", { name: "Changes from the blueprint" });
  await expect(preview.getByText("Fill in this secret to sync")).toHaveCount(0);
  await preview.getByText("Replace with the blueprint's").click();
  await preview.getByRole("button", { name: "Sync", exact: true }).click();
  await expect(page.getByText(/Synced a1b2c3d/)).toBeVisible();
  await expect(part.getByTestId("last-sync")).toContainText("a1b2c3d Lower the view distance");

  // Up to date now: the header has nothing to show.
  await expect(page.getByRole("button", { name: "Blueprint changes" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("blueprints: connect GitHub for a private repo", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/valheim/settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  await part.getByRole("button", { name: "Link a blueprint" }).click();
  const link = page.getByRole("dialog", { name: "Link a blueprint" });
  await link.getByLabel("Blueprint").fill("acme/private");
  await link.getByRole("button", { name: "Find servers" }).click();
  await expect(link.getByRole("alert")).toContainText("can't read acme/private");

  const github = link.getByRole("region", { name: "GitHub" });
  await github.getByRole("button", { name: "Connect GitHub" }).click();
  await github.getByLabel("GitHub token").fill("nonsense");
  await github.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page.getByText("GitHub doesn't accept that token.").first()).toBeVisible();
  // Connected, it looks at the repo again by itself.
  await github.getByLabel("GitHub token").fill("github_pat_abc");
  await github.getByLabel("GitHub token").press("Enter");
  await link.getByLabel("Which server is this?").selectOption("game");
  await link.getByRole("button", { name: "Link", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Changes from the blueprint" })
    .getByRole("button", { name: "Cancel" })
    .click();

  const linked = part.getByRole("region", { name: "GitHub" });
  await expect(linked).toContainText("signed in to GitHub as ada");
  await linked.getByRole("button", { name: "Disconnect" }).click();
  await expect(linked).toContainText("Private repo?");
  expect(errors).toEqual([]);
});

test("blueprints: save a server as one and follow it", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/valheim/settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  await part.getByRole("button", { name: "Save as blueprint" }).click();

  const save = page.getByRole("dialog", { name: "Save as blueprint" });
  await expect(save.getByLabel("New folder")).toHaveValue(/^~\/Projects\//);
  await save.getByLabel("New folder").fill("~/Projects/vikings-blueprint");
  await save.getByRole("button", { name: "Save", exact: true }).click();

  const done = page.getByRole("dialog", { name: "Saved as a blueprint" });
  await expect(done).toContainText("1 jar left out");
  await expect(done).toContainText("LUCKPERMS_PASSWORD");
  await done.getByRole("button", { name: "Done" }).click();
  // It follows the new blueprint now.
  await expect(part).toContainText("vikings-blueprint");
  expect(errors).toEqual([]);
});

/** Links a server to acme/servers on main, fills in its secret and syncs it (stopped). */
async function linkAndSync(page: Page, id: string) {
  await page.goto(`/#/servers/${id}/settings`);
  const part = page.getByRole("region", { name: "Blueprint" });
  await part.getByRole("button", { name: "Link a blueprint" }).click();
  const link = page.getByRole("dialog", { name: "Link a blueprint" });
  await link.getByLabel("Blueprint").fill("acme/servers");
  await link.getByLabel("Branch").fill("main");
  await link.getByRole("button", { name: "Find servers" }).click();
  await link.getByLabel("Which server is this?").selectOption("game");
  await link.getByRole("checkbox", { name: "I trust this blueprint" }).check();
  await link.getByRole("button", { name: "Link", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Changes from the blueprint" })
    .getByRole("button", { name: "Cancel" })
    .click();
  await part.getByLabel(/DB_PASSWORD/).fill("hunter2");
  await part.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved DB_PASSWORD")).toBeVisible();
  await part.getByRole("button", { name: "Check for changes" }).click();
  const preview = page.getByRole("dialog", { name: "Changes from the blueprint" });
  await preview.getByRole("button", { name: "Sync", exact: true }).click();
  await expect(part.getByTestId("last-sync")).toContainText("a1b2c3d");
  return part;
}

test("blueprints: history, roll back, follow again and what happens on changes", async ({
  page,
}) => {
  const errors = watchErrors(page);
  const part = await linkAndSync(page, "valheim");
  await expect(part.getByTestId("blueprint-version")).toHaveText("Following main");

  // The history: what it runs now, a failed sync (and why), an older one.
  const history = part.getByRole("list", { name: "History" });
  const rows = history.getByRole("listitem");
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toContainText("Now");
  await expect(rows.nth(1)).toContainText("Failed");
  await rows.nth(1).getByText("Why it didn't work").click();
  await expect(rows.nth(1)).toContainText("It crashed soon after starting");
  await expect(rows.nth(1).getByRole("button", { name: "Roll back to this" })).toHaveCount(0);

  // Roll back to the first version: confirm, see what changes, sync.
  await rows.nth(2).getByRole("button", { name: "Roll back to this" }).click();
  await page
    .getByRole("dialog", { name: "Roll back to 0123456?" })
    .getByRole("button", { name: "Roll back" })
    .click();
  let preview = page.getByRole("dialog", { name: "Changes from the blueprint" });
  await expect(preview).toContainText("First version");
  await preview.getByRole("button", { name: "Sync", exact: true }).click();
  await expect(part.getByTestId("blueprint-version")).toHaveText("Pinned to 0123456");
  await expect(part.getByTestId("last-sync")).toContainText("0123456 First version");
  await expect(rows).toHaveCount(4);
  await expect(rows.nth(0)).toContainText("Now");
  // Pinned on purpose: no nudge about newer changes.
  await expect(part.getByText("New changes on")).toHaveCount(0);

  // Follow the branch again: the preview shows the newest changes; not synced yet.
  await part.getByRole("button", { name: "Follow main again" }).click();
  preview = page.getByRole("dialog", { name: "Changes from the blueprint" });
  await expect(preview).toContainText("Lower the view distance");
  await preview.getByRole("button", { name: "Cancel" }).click();
  await expect(part.getByTestId("blueprint-version")).toHaveText("Following main");
  await expect(part.getByRole("status").filter({ hasText: "New changes on main" })).toContainText(
    "a1b2c3d",
  );
  await expect(page.getByRole("button", { name: "Blueprint changes" })).toBeVisible();

  // What happens when it changes.
  const when = part.getByLabel("When it changes");
  await expect(when).toHaveValue("notify");
  await when.selectOption({ label: "Sync at next start" });
  await expect(when).toHaveValue("next_start");
  await when.selectOption({ label: "Do nothing" });
  await expect(when).toHaveValue("off");
  expect(errors).toEqual([]);
});

test("blueprints: use what another server on the same blueprint runs", async ({ page }) => {
  const errors = watchErrors(page);
  await linkAndSync(page, "valheim");

  await openSmp(page, "settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  await expect(part.getByText("Use what Vikings runs")).toHaveCount(0);
  await part.getByRole("button", { name: "Link a blueprint" }).click();
  const link = page.getByRole("dialog", { name: "Link a blueprint" });
  await link.getByLabel("Blueprint").fill("acme/servers");
  await link.getByRole("button", { name: "Find servers" }).click();
  await link.getByLabel("Which server is this?").selectOption("proxy");
  await link.getByRole("button", { name: "Link", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Changes from the blueprint" })
    .getByRole("button", { name: "Cancel" })
    .click();

  await expect(part.getByText("Use what Vikings runs")).toBeVisible();
  await part.getByRole("button", { name: "Use it" }).click();
  await page
    .getByRole("dialog", { name: "Use what Vikings runs?" })
    .getByRole("button", { name: "Use it" })
    .click();
  await expect(page.getByRole("dialog", { name: "Changes from the blueprint" })).toContainText(
    "a1b2c3d",
  );
  await page.keyboard.press("Escape");
  await expect(part.getByTestId("blueprint-version")).toHaveText("Pinned to a1b2c3d");
  expect(errors).toEqual([]);
});

test("blueprints: make servers from one, then start and stop the network", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/new");
  await page.getByRole("button", { name: "From a blueprint…" }).click();
  const dialog = page.getByRole("dialog", { name: "New servers from a blueprint" });
  await dialog.getByLabel("Blueprint").fill("acme/servers");
  await dialog.getByRole("button", { name: "Find servers" }).click();
  // What it brings, and where it runs: in containers, unless it's trusted.
  await expect(dialog).toContainText("It brings 2 plugins");
  await expect(dialog).toContainText("Its servers run in containers");

  // Both are picked; the EULA comes first.
  const make = dialog.getByRole("button", { name: "Make 2 servers" });
  await expect(make).toBeDisabled();
  await dialog.getByRole("checkbox", { name: "I accept Minecraft's EULA" }).check();
  await make.click();
  await expect(page.getByText("Made 2 servers from acme/servers")).toBeVisible();
  await expect(page).toHaveURL(/#\/servers\/servers-game\/console/);

  // Its network: both, in start order, started and stopped together.
  await page.goto("/#/servers/servers-game/settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  const network = part.getByRole("list", { name: "Network" });
  await expect(network.getByRole("listitem")).toHaveCount(2);
  await expect(network.getByRole("listitem").nth(0)).toContainText("game");
  await expect(network.getByRole("link", { name: "servers proxy" })).toBeVisible();
  await part.getByRole("button", { name: "Start all", exact: true }).click();
  await expect(page.getByText("Started 2 server(s).")).toBeVisible();
  await part.getByRole("button", { name: "Stop all", exact: true }).click();
  await expect(page.getByText("Stopped 2 server(s).")).toBeVisible();

  // Restarting asks first.
  await part.getByRole("button", { name: "Restart all" }).click();
  const ask = page.getByRole("dialog", { name: "Restart all 2 servers?" });
  await expect(ask).toContainText("one at a time");
  await ask.getByRole("button", { name: "Restart all" }).click();
  await expect(page.getByText("Restarted 2 server(s).")).toBeVisible();

  // A GitHub blueprint has no dev mode.
  await expect(part.getByRole("switch", { name: "Dev mode" })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("blueprints: a network's servers share its LuckPerms database", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/new");
  await page.getByRole("button", { name: "From a blueprint…" }).click();
  const dialog = page.getByRole("dialog", { name: "New servers from a blueprint" });
  await dialog.getByLabel("Blueprint").fill("acme/network");
  await dialog.getByRole("button", { name: "Find servers" }).click();
  await dialog.getByRole("checkbox", { name: "I accept Minecraft's EULA" }).check();
  await dialog.getByRole("button", { name: "Make 2 servers" }).click();
  await expect(page.getByText("Made 2 servers from acme/network")).toBeVisible();

  // Installed and synced: one database, made for the blueprint, used by both.
  await page.goto("/#/servers/network-game/settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  const dbs = part.getByRole("list", { name: "Blueprint databases" });
  await expect(dbs.getByRole("listitem")).toHaveCount(1);
  await expect(dbs).toContainText("luckperms");
  await expect(dbs).toContainText("network_luckperms");
  await expect(dbs).toContainText("used by luckperms");
  await expect(dbs).toContainText("Shared with network proxy");

  // The Databases page has the one database, linked to both servers.
  await page.goto("/#/servers/network-proxy/databases");
  const card = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Unlink network_luckperms" }) });
  await expect(card.getByRole("button", { name: "Copy LUCKPERMS_DB_HOST" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("blueprints: a server keeps its own database when its blueprint has one", async ({ page }) => {
  const errors = watchErrors(page);
  await openSmp(page, "settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  await part.getByRole("button", { name: "Link a blueprint" }).click();
  const link = page.getByRole("dialog", { name: "Link a blueprint" });
  await link.getByLabel("Blueprint").fill("acme/network");
  await link.getByRole("button", { name: "Find servers" }).click();
  await link.getByLabel("Which server is this?").selectOption("game");
  await link.getByRole("checkbox", { name: "I trust this blueprint" }).check();
  await link.getByRole("button", { name: "Link", exact: true }).click();

  // The preview lists it with the other changes.
  let preview = page.getByRole("dialog", { name: "Changes from the blueprint" });
  await expect(preview.getByRole("heading", { name: "Databases" })).toBeVisible();
  await expect(
    preview.getByRole("listitem").filter({
      hasText:
        "Use smp_luckperms (already linked as luckperms) as the blueprint's luckperms database",
    }),
  ).toContainText("Kept");
  await expect(preview).toContainText("a database is never deleted by a sync");
  await preview.getByRole("button", { name: "Cancel" }).click();

  await part.getByLabel(/DB_PASSWORD/).fill("hunter2");
  await part.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Saved DB_PASSWORD")).toBeVisible();
  await part.getByRole("button", { name: "Check for changes" }).click();
  preview = page.getByRole("dialog", { name: "Changes from the blueprint" });
  // It's running (asking first once people are playing).
  await preview.getByRole("button", { name: "Sync and restart" }).click();
  const restartAnyway = page
    .getByRole("dialog", { name: /Restart anyway/ })
    .getByRole("button", { name: "Restart", exact: true });
  const synced = part.getByTestId("last-sync");
  await expect(synced.or(restartAnyway)).toBeVisible({ timeout: 10_000 });
  if (await restartAnyway.isVisible()) await restartAnyway.click();
  await expect(synced).toContainText("a1b2c3d");
  const dbs = part.getByRole("list", { name: "Blueprint databases" });
  await expect(dbs).toContainText("smp_luckperms");
  await expect(dbs).toContainText("Only this server so far");
  expect(errors).toEqual([]);
});

test("blueprints: dev mode for a blueprint in a folder", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/new");
  await page.getByRole("button", { name: "From a blueprint…" }).click();
  const dialog = page.getByRole("dialog", { name: "New servers from a blueprint" });
  await dialog.getByLabel("Blueprint").fill("~/Projects/acme-net");
  await dialog.getByRole("button", { name: "Find servers" }).click();
  // Only one of its servers.
  await dialog.getByText("proxy", { exact: true }).click();
  await dialog.getByRole("checkbox", { name: "I accept Minecraft's EULA" }).check();
  await dialog.getByRole("button", { name: "Make 1 server" }).click();
  await expect(page).toHaveURL(/#\/servers\/acme-net-game\/console/);

  await page.goto("/#/servers/acme-net-game/settings");
  const part = page.getByRole("region", { name: "Blueprint" });
  // Alone on its blueprint: no network.
  await expect(part.getByText("Last sync")).toBeVisible();
  await expect(part.getByRole("list", { name: "Network" })).toHaveCount(0);
  await expect(page.locator("header").getByText("Dev", { exact: true })).toHaveCount(0);
  await part.getByRole("switch", { name: "Dev mode" }).click();
  await expect(page.getByText("Dev mode is on")).toBeVisible();
  await expect(page.locator("header").getByText("Dev", { exact: true })).toBeVisible();
  expect(errors).toEqual([]);
});

test("an update waits with the header's actions, and says what it does first", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/terraria/console");
  const main = page.getByRole("main");
  // It takes no room of its own: no banner pushes the tab down when the check answers.
  await main.getByRole("button", { name: "Update ready", exact: true }).click();
  const popup = page.getByRole("dialog");
  await expect(popup.getByText(/^An update for Terraria .*is ready\./)).toBeVisible();
  await expect(
    popup.getByText("Raptr backs it up first and undoes it if the server won't start."),
  ).toBeVisible();
  await popup.getByRole("button", { name: "Update now" }).click();
  await expect(page.getByText("Updating to build 132")).toBeVisible();
  expect(errors).toEqual([]);
});

test("AI tools get the core tools, and more groups once turned on", async ({ page }) => {
  const errors = watchErrors(page);
  await page.goto("/#/servers/valheim/console");
  await page.getByRole("button", { name: "Settings" }).click();
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "AI tools" }).click();
  const claude = dialog.getByRole("listitem").filter({ hasText: "Claude Code" });
  await expect(claude.getByText("connected")).toBeVisible();
  await dialog.getByRole("switch", { name: "Databases" }).click();
  await expect(claude.getByText("needs an update")).toBeVisible();
  await claude.getByRole("button", { name: "Show setup steps" }).click();
  await expect(claude.getByText("raptr mcp --tools core,databases")).toBeVisible();
  await claude.getByRole("button", { name: "Update" }).click();
  await expect(claude.getByText("connected")).toBeVisible();
  expect(errors).toEqual([]);
});
