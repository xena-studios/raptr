// A database host opened to other computers, against the fake engine: the local
// network for a list, the internet for everyone only after typing it, the CA
// certificate, and closing it again.
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { settled } from "./settle.ts";

/** Accessibility problems on the page once it has settled. */
async function violations(page: Page): Promise<string[]> {
  await settled(page);
  const results = await new AxeBuilder({ page })
    .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
    .exclude("[data-base-ui-focus-guard]")
    .analyze();
  // With what axe measured, so a failure says why.
  return results.violations.map(
    (v) =>
      `${v.id}: ${v.nodes.map((n) => `${n.target.join(" ")} ${n.html.slice(0, 120)} (${n.failureSummary?.replace(/\s+/g, " ") ?? ""})`).join(", ")}`,
  );
}

test("databases: open a host to the local network, then the internet, then close it", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto("/#/databases/mariadb");
  const access = page
    .locator("section")
    .filter({ has: page.getByRole("heading", { name: "Access from other computers" }) });
  await expect(access.getByText("Only this computer and the servers using")).toBeVisible();

  // The local network: this network is offered, and another computer added.
  await access.getByRole("button", { name: "Open to the local network…" }).click();
  const allowed = access.getByRole("list", { name: "Allowed addresses" });
  await expect(allowed).toContainText("192.168.1.0/24");
  await access.getByRole("textbox", { name: "Address or network" }).fill("10.0.0.7");
  await access.getByRole("textbox", { name: "What it is" }).fill("Alex's laptop");
  await access.getByRole("button", { name: "Add", exact: true }).click();
  await expect(allowed).toContainText("10.0.0.7");
  await expect(access.getByRole("switch", { name: /Require TLS/ })).toBeChecked();
  await access.getByRole("button", { name: "Save" }).click();
  const ask = page.getByRole("dialog", { name: /Let other computers connect to MariaDB/ });
  await expect(ask).toContainText("with TLS");
  await ask.getByRole("button", { name: "Open it" }).click();
  await expect(access.getByText("Computers on the local network")).toBeVisible();
  await expect(access.getByText("Open", { exact: true })).toBeVisible();
  await expect(access.getByRole("list", { name: "Who may connect" })).toContainText(
    "Alex's laptop",
  );
  // How another computer connects: TLS, checked against the host's CA.
  await expect(access.getByText(/sslMode=verify-full/).first()).toBeVisible();
  const download = page.waitForEvent("download");
  await access.getByRole("button", { name: "Download CA certificate" }).click();
  expect((await download).suggestedFilename()).toBe("raptr-mariadb-ca.pem");
  // Someone not on the list tries, and it shows.
  await expect(access.getByText(/Refused a connection from 192\.168\.1\.77/)).toBeVisible({
    timeout: 10_000,
  });
  expect(await violations(page)).toEqual([]);

  // The internet, for everyone: warned, and only after typing it.
  await access.getByRole("button", { name: "Change…" }).click();
  await access.getByRole("combobox", { name: "Who can connect" }).selectOption("internet");
  await expect(access.getByRole("switch", { name: /Require TLS/ })).toBeDisabled();
  await access.getByRole("textbox", { name: "Address or network" }).fill("0.0.0.0/0");
  await access.getByRole("button", { name: "Add", exact: true }).click();
  await expect(access.getByRole("alert")).toContainText("anyone can try passwords");
  expect(await violations(page)).toEqual([]);
  await access.getByRole("button", { name: "Save" }).click();
  const everyone = page.getByRole("dialog", { name: /Let anyone on the internet/ });
  const open = everyone.getByRole("button", { name: "Open to everyone" });
  await expect(open).toBeDisabled();
  await everyone.getByRole("textbox").fill("everyone");
  await open.click();
  await expect(access.getByText("Computers on the internet")).toBeVisible();

  // Closed: nobody else, and its list kept for next time.
  await access.getByRole("button", { name: "Close to other computers" }).click();
  await expect(access.getByText("Only this computer and the servers using")).toBeVisible();
  await page.goto("/#/databases");
  await expect(page.getByText(/open to the (local network|internet)/)).toHaveCount(0);
  expect(errors).toEqual([]);
});
