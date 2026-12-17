// Settings → Storage against the fake engine: moving servers to another folder (it
// takes the fake about three seconds), and the folders Raptr refuses.
import { expect, test } from "@playwright/test";

test("move servers to another folder and back", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/#/?settings=storage");
  const dialog = page.getByRole("dialog");
  await expect(page.getByRole("heading", { name: "Where servers are kept" })).toBeVisible();
  await expect(page.getByText("/fake/Raptr").first()).toBeVisible();

  // A synced folder is refused, with why.
  const folder = page.getByRole("textbox", { name: "An empty folder for servers" });
  await folder.fill("/Users/me/Dropbox/Raptr");
  await page.getByRole("button", { name: "Move", exact: true }).click();
  await dialog.getByRole("button", { name: "Move" }).click();
  await expect(page.getByText(/synced by Dropbox/).first()).toBeVisible();

  await folder.fill("/Volumes/Games/Raptr");
  await page.getByRole("button", { name: "Move", exact: true }).click();
  await expect(dialog.getByText("/Volumes/Games/Raptr")).toBeVisible();
  await dialog.getByRole("button", { name: "Move" }).click();
  await expect(page.getByRole("progressbar", { name: /Moving servers/ })).toBeVisible();
  await expect(page.getByText(/^Moved\./)).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText("/Volumes/Games/Raptr").first()).toBeVisible();

  await page.getByRole("button", { name: "Move back to the data folder" }).click();
  await dialog.getByRole("button", { name: "Move" }).click();
  await expect(page.getByRole("button", { name: "Move back to the data folder" })).toHaveCount(0, {
    timeout: 10_000,
  });
  expect(errors).toEqual([]);
});
