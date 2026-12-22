import { expect, test, type Page } from "@playwright/test";
import { audit } from "./audit";
import { EMAIL, PASSWORD, register, skipCookieNotice } from "./helpers";

const TITLE = "Terms of Service and Privacy Policy updated";
const mustAccept = (page: Page) => page.evaluate(() => localStorage.setItem("mock:must-accept", "1"));

test("changed terms block the app until the person agrees, signs out, or goes to export or delete", async ({ page }) => {
  await skipCookieNotice(page);
  await register(page);
  await expect(page.getByRole("dialog")).toHaveCount(0);

  await mustAccept(page);
  await page.reload();
  const dialog = page.getByRole("dialog", { name: TITLE });
  await expect(dialog).toBeVisible();
  await expect(page.locator("h1")).toHaveText("Papers");
  await audit(page, "updated terms dialog");
  await page.screenshot({ path: "e2e/screenshots/desktop/updated-terms-dialog.png" });

  // It names the documents, links to them in a new tab, and nothing is ticked for the person.
  for (const [name, href] of [["Terms of Service", "/legal/terms"], ["Privacy Policy", "/legal/privacy"]] as const) {
    const link = dialog.getByRole("link", { name });
    await expect(link).toHaveAttribute("href", href);
    await expect(link).toHaveAttribute("target", "_blank");
  }
  const box = dialog.getByLabel("I agree to the updated Terms of Service and Privacy Policy");
  await expect(box).not.toBeChecked();
  // Both ways out are plain buttons of the same size, side by side.
  const [go, out] = [dialog.getByRole("button", { name: "Continue" }), dialog.getByRole("button", { name: "Sign out" })];
  expect((await go.boundingBox())?.height).toBe((await out.boundingBox())?.height);
  expect((await go.boundingBox())?.y).toBe((await out.boundingBox())?.y);

  // There is no way round it: not Escape, not Continue without the tick, not another screen.
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await go.click();
  await expect(dialog.getByRole("alert")).toHaveText("Tick the box to continue, or sign out.");
  await page.goto("/app/settings/models");
  await expect(dialog).toBeVisible();
  await expect(page.getByRole("button", { name: "Add provider" })).toHaveCount(0);

  // Export and deletion stay reachable without agreeing, and so do the documents themselves.
  await dialog.getByRole("link", { name: "Export or delete my account instead" }).click();
  await expect(page).toHaveURL(/\/app\/settings\/account$/);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByText(/The Terms of Service and the Privacy Policy changed and you have not agreed to the new version\./)).toBeVisible();
  await expect(page.getByRole("link", { name: "Export my data" })).toHaveAttribute("href", "/api/me/export");
  await expect(page.getByRole("button", { name: "Delete account" })).toBeEnabled();
  await audit(page, "account page before agreeing");
  await page.goto("/legal/terms");
  await expect(page.getByRole("heading", { level: 1, name: "Terms of Service" })).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // Signing out is offered next to Continue, and signing back in asks again.
  await page.goto("/app/settings/account");
  await page.getByRole("link", { name: "Read and agree" }).click();
  await dialog.getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.getByLabel("Email").fill(EMAIL);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Log in" }).click();
  await expect(dialog).toBeVisible();

  // Agreeing is recorded by the server before the app opens.
  await box.check();
  await go.click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("main")).toBeFocused();
  await page.getByRole("link", { name: "Models", exact: true }).click();
  await expect(page.getByRole("button", { name: "Add provider" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("button", { name: "Add provider" })).toBeVisible();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("an account can be deleted without agreeing to the changed terms", async ({ page }) => {
  await skipCookieNotice(page);
  await register(page);
  await mustAccept(page);
  await page.goto("/app/settings/account");
  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "Delete account" }).click();
  await page.getByRole("dialog", { name: "Delete your account?" }).getByRole("button", { name: "Delete account" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.getByLabel("Email").fill(EMAIL);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Log in" }).click();
  await expect(page.getByRole("alert")).toContainText("do not match an account");
});
