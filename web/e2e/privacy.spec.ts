import { expect, test } from "@playwright/test";
import {
  EMAIL, addDemoModel, addProvider, openTab, providerCard, register, setSpeed, startPaper, waitForRunToFinish,
} from "./helpers";

test("no request leaves the page's origin", async ({ page, baseURL }) => {
  const origin = new URL(baseURL ?? "").origin;
  const requests: string[] = [];
  page.on("request", (r) => requests.push(r.url()));
  await setSpeed(page, 10);

  await page.goto("/login");
  await page.goto("/about");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await register(page);
  await addDemoModel(page);
  await startPaper(page);
  await waitForRunToFinish(page);
  for (const tab of ["PDF", "Thinking", "Sources", "History"]) await openTab(page, tab);
  await expect(page.frameLocator('iframe[title="PDF preview of the paper"]').owner()).toBeAttached();
  await page.getByRole("link", { name: "Account", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Your data" })).toBeVisible();
  await page.evaluate(() => document.fonts.ready);

  expect(requests.length).toBeGreaterThan(10);
  expect(requests.some((u) => u.endsWith(".woff2")), "the self-hosted fonts were requested").toBe(true);
  expect(requests.filter((u) => new URL(u).origin !== origin)).toEqual([]);
  // Nothing in the page points a resource at another origin either; links people can follow do not count.
  const foreign = await page.evaluate((own) => {
    const urls = [...document.querySelectorAll("script[src], link[href], img[src], iframe[src], source[src], video[src], audio[src]")]
      .map((el) => (el as HTMLScriptElement).src || (el as HTMLLinkElement).href);
    return urls.filter((u) => new URL(u, location.href).origin !== own);
  }, origin);
  expect(foreign).toEqual([]);
  expect(await page.locator("script:not([src])").count(), "no inline scripts").toBe(0);
});

test("an API key is never shown again after it is saved", async ({ page }) => {
  const secret = "sk-mock-do-not-show-9f3a";
  await register(page);
  await page.getByRole("link", { name: "Models", exact: true }).click();
  await page.getByRole("button", { name: "Add provider" }).click();
  await page.getByRole("dialog").getByLabel(/^Anthropic/).check();
  const key = page.getByRole("dialog").getByLabel(/^API key/);
  await expect(key).toHaveAttribute("type", "password");
  await expect(key).toHaveAttribute("autocomplete", "off");
  await page.keyboard.press("Escape");
  await addProvider(page, "Anthropic", [], secret);
  const card = providerCard(page, "Anthropic");
  await expect(card).toContainText("Key ending in 9f3a");
  await card.getByRole("button", { name: "Edit" }).click();
  const editKey = page.getByRole("dialog").getByLabel(/API key/);
  await expect(editKey).toHaveValue("");
  await expect(editKey).toHaveAttribute("type", "password");
  expect(await page.content()).not.toContain(secret);
  await page.reload();
  await expect(providerCard(page, "Anthropic")).toContainText("Key ending in 9f3a");
  expect(await page.content()).not.toContain(secret);
});

test("deleting needs a deliberate second step, and keeping is as easy as deleting", async ({ page }) => {
  await setSpeed(page, 20);
  await register(page);
  await addDemoModel(page);
  await startPaper(page);
  await waitForRunToFinish(page);
  await page.getByRole("link", { name: "Back to papers" }).click();
  await page.getByRole("button", { name: "Delete A narrow reading of the claim" }).click();
  const confirm = page.getByRole("dialog", { name: "Delete this paper?" });
  await expect(confirm.getByRole("button", { name: "Keep paper" })).toBeVisible();
  await confirm.getByRole("button", { name: "Keep paper" }).click();
  await expect(page.getByRole("link", { name: "A narrow reading of the claim" })).toBeVisible();

  await page.getByRole("link", { name: "Account", exact: true }).click();
  await page.getByLabel("Password", { exact: true }).fill("correct horse battery");
  await page.getByRole("button", { name: "Delete account" }).click();
  const gone = page.getByRole("dialog", { name: "Delete your account?" });
  await gone.getByRole("button", { name: "Keep account" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Account" })).toBeVisible();
  await page.getByRole("button", { name: "Delete account" }).click();
  await gone.getByRole("button", { name: "Delete account" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.getByLabel("Email").fill(EMAIL);
  await page.getByLabel("Password").fill("correct horse battery");
  await page.getByRole("button", { name: "Log in" }).click();
  await expect(page.getByRole("alert")).toBeVisible();
});
