import { expect, test, type Page } from "@playwright/test";
import {
  EMAIL, addDemoModel, addProvider, openTab, providerCard, register, setSpeed, skipCookieNotice, startPaper, waitForRunToFinish,
} from "./helpers";

const analyticsRequests = (page: Page): string[] => {
  const seen: string[] = [];
  page.on("request", (r) => { if (r.url().includes("mock-analytics")) seen.push(r.url()); });
  return seen;
};
const allowAnalyticsFlag = (page: Page) => page.addInitScript(() => localStorage.setItem("mock:analytics", "1"));

test("no request leaves the page's origin", async ({ page, baseURL }) => {
  const origin = new URL(baseURL ?? "").origin;
  const requests: string[] = [];
  page.on("request", (r) => requests.push(r.url()));
  await setSpeed(page, 10);
  await skipCookieNotice(page);

  await page.goto("/login");
  await page.goto("/legal/privacy");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.goto("/unsubscribe?token=demo");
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

test("the cookie notice stores nothing until it is answered, and does not come back", async ({ page }) => {
  await page.goto("/login");
  const notice = page.getByRole("region", { name: "Cookies" });
  await expect(notice).toContainText("one essential cookie");
  await expect(notice.getByRole("button")).toHaveText(["OK"]);
  expect(await page.evaluate(() => localStorage.getItem("cookie-choice"))).toBeNull();
  // The notice is part of the page flow: it covers nothing and the form under it works.
  await page.getByLabel("Email").fill(EMAIL);
  await notice.getByRole("button", { name: "OK" }).click();
  await expect(notice).toHaveCount(0);
  const stored = await page.evaluate(() => JSON.parse(localStorage.getItem("cookie-choice") ?? "null") as { choice: string; at: string });
  expect(stored.choice).toBe("acknowledged");
  expect(Number.isNaN(Date.parse(stored.at))).toBe(false);
  await page.reload();
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(notice).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Cookie settings" })).toHaveCount(0);
});

test("analytics loads only after Allow, and declining is as easy as accepting", async ({ page }) => {
  await allowAnalyticsFlag(page);
  const loaded = analyticsRequests(page);
  await page.goto("/login");
  const notice = page.getByRole("region", { name: "Cookies" });
  const decline = notice.getByRole("button", { name: "Essential only" });
  const allow = notice.getByRole("button", { name: "Allow analytics" });
  await expect(decline).toBeVisible();
  expect(await decline.getAttribute("class")).toBe(await allow.getAttribute("class"));
  expect((await decline.boundingBox())?.height).toBe((await allow.boundingBox())?.height);
  // Declining comes first in reading and tab order.
  expect(await notice.getByRole("button").allTextContents()).toEqual(["Essential only", "Allow analytics"]);

  await page.waitForTimeout(300);
  expect(loaded).toEqual([]);
  await decline.click();
  await expect(notice).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await expect(notice).toHaveCount(0);
  await page.waitForTimeout(300);
  expect(loaded).toEqual([]);
  expect(await page.locator("#operator-analytics").count()).toBe(0);

  // The choice can be changed from the footer at any time.
  await page.getByRole("button", { name: "Cookie settings" }).click();
  await expect(notice).toBeFocused();
  await expect(notice).toContainText("Current choice: essential only");
  await allow.click();
  await expect.poll(() => loaded.length).toBe(1);
  await expect.poll(() => page.evaluate(() => (window as { mockAnalyticsLoaded?: boolean }).mockAnalyticsLoaded)).toBe(true);
  await page.reload();
  await expect.poll(() => loaded.length).toBe(2);
});

test("registration asks for consent with separate, unticked boxes and records exactly what was ticked", async ({ page }) => {
  await skipCookieNotice(page);
  await page.goto("/register");
  const terms = page.getByLabel(/I agree to the Terms of Service/);
  const age = page.getByLabel(/or older/);
  const marketing = page.getByLabel("Email me product updates");
  for (const box of [terms, age, marketing]) await expect(box).not.toBeChecked();
  await expect(page.getByLabel("Password")).toHaveAttribute("type", "password");

  await page.getByLabel("Email", { exact: true }).fill(EMAIL);
  await page.getByLabel("Password").fill("correct horse battery");
  await page.getByRole("button", { name: "Create account" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "Tick both boxes above" })).toBeVisible();
  await expect(page).toHaveURL(/\/register$/);
  await terms.check();
  await age.check();
  await page.getByRole("button", { name: "Create account" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Papers" })).toBeVisible();

  // Marketing stayed off, and it can be changed later; the change shows as saved only after the server confirmed it.
  await page.getByRole("link", { name: "Account", exact: true }).click();
  await expect(page.getByLabel("Email me product updates")).not.toBeChecked();
  await page.getByLabel("Email me product updates").click();
  await expect(page.getByText("Saved. Product-update emails are on.")).toBeVisible();
  await expect(page.getByLabel("Email me product updates")).toBeChecked();
});

test("an API key is never shown again after it is saved", async ({ page }) => {
  const secret = "sk-mock-do-not-show-9f3a";
  await skipCookieNotice(page);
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
  await skipCookieNotice(page);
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
