// Settings → About → "Remove Raptr from this computer…" against the fake engine: what
// goes, the box that deletes servers and backups too (off, with a warning and the size),
// and the last screen, which says how to delete the app and only lets Raptr quit.
import { expect, test } from "@playwright/test";

test("remove Raptr, keeping servers and backups", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/#/?settings=about");
  await page.getByRole("button", { name: "Remove Raptr from this computer…" }).click();

  const dialog = page.getByRole("dialog", { name: "Remove Raptr from this computer?" });
  const removed = dialog.getByRole("list", { name: "What's removed" });
  await expect(removed.getByText("Opening at login")).toBeVisible();
  await expect(removed.getByText("Raptr in Claude Code")).toBeVisible();
  await expect(removed.getByText("/Users/me/.claude.json")).toBeVisible();

  // Off by default: the data stays, and the dialog says where.
  const box = dialog.getByRole("checkbox", { name: /Also delete my servers and backups/ });
  await expect(box).not.toBeChecked();
  await expect(dialog.getByText(/\(5\.0 GB\)/)).toBeVisible();
  await expect(dialog.getByText(/they stay in/)).toBeVisible();
  // Ticked: a plain warning and every folder that goes; unticked again before going on.
  await box.click();
  await expect(dialog.getByRole("alert")).toContainText("can't be undone");
  await expect(dialog.getByRole("alert")).toContainText("/fake/Raptr");
  await expect(dialog.getByRole("button", { name: "Remove Raptr and delete data" })).toBeVisible();
  await box.click();
  await expect(dialog.getByRole("alert")).toHaveCount(0);

  await dialog.getByRole("button", { name: "Remove Raptr", exact: true }).click();
  const done = page.getByRole("dialog", { name: "Raptr is removed from this computer" });
  await expect(done.getByRole("list", { name: "What was done" })).toContainText(
    "Stopped opening at login",
  );
  await expect(done.getByText("Your servers, backups and settings are still in:")).toBeVisible();
  await expect(done.getByText("/fake/Raptr", { exact: true })).toBeVisible();
  await expect(done.getByText("Drag Raptr from Applications to the Trash.")).toBeVisible();
  // No way back into the app: only quitting.
  await expect(done.getByRole("button", { name: "Close" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(done).toBeVisible();
  await expect(done.getByRole("button", { name: "Quit Raptr" })).toBeVisible();
  expect(errors).toEqual([]);
});

test("cancelling removes nothing", async ({ page }) => {
  await page.goto("/#/?settings=about");
  await page.getByRole("button", { name: "Remove Raptr from this computer…" }).click();
  const dialog = page.getByRole("dialog", { name: "Remove Raptr from this computer?" });
  await expect(dialog.getByText("Opening at login")).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  // Still all there.
  await page.getByRole("button", { name: "Remove Raptr from this computer…" }).click();
  await expect(page.getByText("Raptr in Claude Code")).toBeVisible();
});
