// A MongoDB database against the fake engine: made from a server's Databases tab, its
// collections and documents browsed, filtered, added, edited and deleted one at a time,
// and a find that only reads.
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { settled } from "./settle.ts";

/** Every console error on the page, so a flow fails on one. */
function watchErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  return errors;
}

/** Accessibility problems on the page once it has settled. */
async function violations(page: Page): Promise<string[]> {
  await settled(page);
  const results = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .exclude("[data-base-ui-focus-guard]")
    .analyze();
  return results.violations.map(
    (v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`,
  );
}

/** A server's new MongoDB database, then its page. */
async function makeShop(page: Page) {
  await page.goto("/#/servers/smp/databases");
  // Survival SMP is still starting when the page opens; wait until it runs (its update
  // check answers then, and "Update ready" joins the header's actions) before clicking.
  await expect(
    page.getByRole("main").getByRole("button", { name: "Update ready", exact: true }),
  ).toBeVisible({ timeout: 10_000 });
  await page.getByRole("combobox", { name: "Engine" }).selectOption("mongodb");
  await expect(page.getByText("Raptr sets up MongoDB the first time.")).toBeVisible();
  await page.getByRole("textbox", { name: "New database's name" }).fill("shop");
  await page.getByRole("button", { name: "New database", exact: true }).click();
  const card = page
    .getByRole("listitem")
    .filter({ has: page.getByRole("button", { name: "Unlink smp_shop" }) });
  await expect(card.getByText("MongoDB", { exact: true }).first()).toBeVisible();
  return card;
}

test("databases: make a MongoDB one from a server", async ({ page }) => {
  const errors = watchErrors(page);
  const card = await makeShop(page);
  await expect(card.getByRole("button", { name: "Copy SHOP_MONGODB_URI" })).toBeVisible();
  await expect(card.getByRole("button", { name: "Copy SHOP_DATABASE_URL" })).toBeVisible();
  await expect(card.getByText("19017")).toBeVisible();

  // Its files: a mongodump archive or JSON in, an archive out.
  await card.getByRole("button", { name: "Export smp_shop" }).click();
  let dialog = page.getByRole("dialog", { name: "Export smp_shop" });
  await expect(dialog).toContainText("smp_shop-<date>.archive.gz");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await card.getByRole("button", { name: "Import into smp_shop" }).click();
  dialog = page.getByRole("dialog", { name: "Import into smp_shop" });
  await expect(dialog).toContainText(".archive.gz");
  await dialog.getByRole("button", { name: "Cancel" }).click();

  await page.goto("/#/databases");
  await expect(page.getByText(/MongoDB 8\.0 · port 19017 on this computer/)).toBeVisible();
  expect(errors).toEqual([]);
});

test("databases: browse a MongoDB database's documents, edit one and find", async ({ page }) => {
  const errors = watchErrors(page);
  await makeShop(page);
  await page.getByRole("button", { name: "Browse smp_shop" }).click();
  // The page's title, not the "Made smp_shop" toast that may still be showing.
  await expect(
    page.getByRole("main").getByRole("heading", { level: 1, name: /smp_shop/ }),
  ).toBeVisible();

  // Its collections, a view among them.
  const collections = page.getByRole("list", { name: "Collections" });
  await expect(collections.getByRole("button", { name: /rich_players\s*view/ })).toBeVisible();
  await collections.getByRole("button", { name: /^players/ }).click();
  const docs = page.getByRole("list", { name: "Documents of players" });
  await expect(docs.getByText(/"name": "jeb_"/)).toBeVisible();
  expect(await violations(page)).toEqual([]);

  // Filtered by JSON; shell syntax is refused, with what to write instead.
  const filter = page.getByRole("textbox", { name: "Filter", exact: true });
  await filter.fill('{"name": "Notch"}');
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await expect(docs.getByText(/"name": "jeb_"/)).toHaveCount(0);
  await expect(docs.getByText(/"name": "Notch"/)).toBeVisible();
  await filter.fill("{name: 'Notch'}");
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await expect(page.getByRole("alert").filter({ hasText: "The filter isn't JSON" })).toBeVisible();
  await page.getByRole("button", { name: "Clear" }).click();

  // Edited as canonical extended JSON, by its _id.
  await page.getByRole("button", { name: "Edit document 1" }).click();
  let dialog = page.getByRole("dialog", { name: "Edit document" });
  const text = dialog.getByLabel("Document");
  await expect(text).toHaveValue(/"\$numberInt": "120"/);
  await text.fill((await text.inputValue()).replace('"$numberInt": "120"', '"$numberInt": "777"'));
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(docs.getByText(/"coins": 777/)).toBeVisible();

  // Added, then deleted.
  await page.getByRole("button", { name: "Add document" }).click();
  dialog = page.getByRole("dialog", { name: "Add a document" });
  await dialog.getByLabel("Document").fill('{"name": "Alex", "coins": 3}');
  await dialog.getByRole("button", { name: "Add document" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(docs.getByText(/"name": "Alex"/)).toBeVisible();
  await page.getByRole("button", { name: "Delete document 4" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete" }).click();
  await expect(docs.getByText(/"name": "Alex"/)).toHaveCount(0);

  // A document too big to show whole can't be edited here.
  await collections.getByRole("button", { name: /^events/ }).click();
  await expect(page.getByRole("button", { name: "Edit document 1" })).toBeDisabled();

  // A find only reads, as a read-only user.
  await page.getByRole("tab", { name: "Find" }).click();
  await page.getByRole("combobox", { name: "Collection" }).selectOption("players");
  await expect(page.getByText("Read-only", { exact: true })).toBeVisible();
  await page.getByRole("textbox", { name: "Find filter" }).fill('{"coins": {"$gt": 500}}');
  await page.getByRole("textbox", { name: "Projection" }).fill('{"name": 1, "_id": 0}');
  expect(await violations(page)).toEqual([]);
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(
    page.getByText(/Documents 1–3 · as smp_shop_ro in \d+ ms · read-only/),
  ).toBeVisible();
  const found = page.getByRole("list", { name: "Found documents" });
  await expect(found.getByText(/"name": "Dinnerbone"/)).toBeVisible();

  // A page at a time: the same find again for the next ones.
  await page.getByRole("textbox", { name: "Find sort" }).fill('{"name": 1}');
  await page.getByRole("textbox", { name: "Most documents" }).fill("2");
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(page.getByText(/Documents 1–2, and more · as smp_shop_ro/)).toBeVisible();
  await expect(found.getByText(/"name": "jeb_"/)).toHaveCount(0);
  await page.getByRole("button", { name: "Load more documents" }).click();
  await expect(page.getByText(/Documents 1–3 · as smp_shop_ro/)).toBeVisible();
  await expect(found.getByText(/"name": "jeb_"/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Load more documents" })).toHaveCount(0);

  // A pipeline that would write is refused.
  await page.getByRole("button", { name: "Aggregation pipeline" }).click();
  await page.getByRole("textbox", { name: "Pipeline" }).fill('[{"$out": "copy"}]');
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(page.getByRole("alert").filter({ hasText: "Finds are read-only" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("databases: MongoDB's documents fit a narrow window", async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 800 });
  const errors = watchErrors(page);
  await makeShop(page);
  await page.goto("/#/databases/mongodb/smp_shop");
  await page
    .getByRole("list", { name: "Collections" })
    .getByRole("button", { name: /^players/ })
    .click();
  await expect(page.getByRole("list", { name: "Documents of players" })).toBeVisible();
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > document.documentElement.clientWidth,
  );
  expect(overflow).toBe(false);
  expect(errors).toEqual([]);
});
