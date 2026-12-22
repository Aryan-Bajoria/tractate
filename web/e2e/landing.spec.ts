import { expect, test, type Page } from "@playwright/test";
import { audit } from "./audit";
import { loadPictures, register, skipCookieNotice } from "./helpers";

const flag = (page: Page, name: string) => page.addInitScript((key) => localStorage.setItem(key, "1"), `mock:${name}`);

test.beforeEach(async ({ page }) => {
  await skipCookieNotice(page);
});

test("the start page says what the product does, what it cannot do, and leads to an account", async ({ page, baseURL }) => {
  const origin = new URL(baseURL ?? "").origin;
  const requests: string[] = [];
  const failed: string[] = [];
  page.on("request", (r) => requests.push(r.url()));
  page.on("response", (r) => { if (r.status() >= 400 && !r.url().endsWith("/api/me")) failed.push(`${r.status()} ${r.url()}`); });

  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Several models write one paper from your thesis");
  await expect(page).toHaveTitle(/^Working Title: /);
  await loadPictures(page);
  await audit(page, "start page");

  // The name comes from the server's config, in the header and in the pitch.
  await expect(page.getByRole("banner").getByRole("link", { name: "Working Title" })).toHaveAttribute("href", "/");
  const main = page.getByRole("main");
  await expect(main.getByText(/^Working Title gives your thesis to the models you connect/)).toBeVisible();
  // The limits sit with the pitch, above the first picture.
  await expect(main.getByText(/Check the paper before you rely on it\. Models make mistakes, and what they say about a source rests on its abstract, not its full text\./)).toBeVisible();
  await expect(main.getByText("Sample text, written for this page. It is not the output of a run.")).toBeVisible();
  await expect(main.getByText(/PDF, LaTeX source \(\.tex\), .* EPUB, Rich text \(\.rtf\)\. Each paper carries a statement that AI models wrote it\./)).toBeVisible();

  // Headings go in order: one h1, then h2s.
  expect(await main.getByRole("heading").evaluateAll((hs) => hs.map((h) => h.tagName))).toEqual(["H1", ...Array<string>(8).fill("H2")]);
  // Every picture is one of ours and says what it shows.
  const pictures = await main.getByRole("img").evaluateAll((imgs) => imgs.map((i) => ({ src: (i as HTMLImageElement).src, alt: (i as HTMLImageElement).alt })));
  expect(pictures).toHaveLength(4);
  for (const p of pictures) {
    expect(new URL(p.src).origin).toBe(origin);
    expect(p.alt.length).toBeGreaterThan(60);
  }

  // Nothing the brief rules out: proof by numbers or names, prices, badges, urgency, promises.
  // (The sample thesis speaks of a "best-known critique", which is not a claim about the product.)
  const text = (await page.locator("body").innerText()).replace(/\s+/g, " ");
  expect(text).not.toMatch(/trusted by|testimonial|\bcustomers?\b|\breviews? from|\brated\b|\bstars?\b|users worldwide/i);
  expect(text).not.toMatch(/\bfree\b|pricing|per month|\$\d|€\d|discount|limited time|hurry|only \d+ left|ends (in|soon)/i);
  expect(text).not.toMatch(/SOC ?2|ISO ?27001|HIPAA|GDPR|certified|compliant|uptime|99\.\d|\bbest\b(?!-known)|publication-ready|accurate|guarantee/i);

  // The footer carries the legal pages and the operator's contact details.
  const footer = page.getByRole("contentinfo");
  await expect(footer.getByRole("link", { name: "Terms of Service" })).toBeVisible();
  await expect(footer.getByRole("link", { name: "Privacy Policy" })).toBeVisible();
  await expect(footer.getByText("Operated by Example Operator Ltd")).toBeVisible();
  await expect(footer.getByText("1 Example Street, Example City")).toBeVisible();
  await expect(footer.getByRole("link", { name: "hello@example.com" })).toHaveAttribute("href", "mailto:hello@example.com");

  // The icon is ours and is served.
  await expect(page.locator('link[rel="icon"]')).toHaveAttribute("href", "/favicon.svg");
  expect((await page.request.get("/favicon.svg")).headers()["content-type"]).toContain("image/svg+xml");
  expect(requests.filter((u) => new URL(u).origin !== origin)).toEqual([]);
  expect(failed).toEqual([]);

  // One primary action and one secondary, repeated at the end of the page.
  await expect(main.getByRole("link", { name: "Create account" })).toHaveCount(2);
  await expect(main.getByRole("link", { name: "Log in" })).toHaveCount(2);
  await main.getByRole("link", { name: "Create account" }).first().click();
  await expect(page.getByRole("heading", { level: 1 })).toContainText("Create your Working Title account");
  for (const box of await page.getByRole("checkbox").all()) await expect(box).not.toBeChecked();
  await page.getByRole("banner").getByRole("link", { name: "Working Title" }).click();
  await page.getByRole("main").getByRole("link", { name: "Log in" }).first().click();
  await expect(page.getByRole("heading", { level: 1 })).toContainText("Log in");
});

test("the start page works from the keyboard and the sample marks authors by more than colour", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "Skip to content" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("main")).toBeFocused();
  await page.keyboard.press("Tab");
  const primary = page.getByRole("main").getByRole("link", { name: "Create account" }).first();
  await expect(primary).toBeFocused();
  expect(await primary.evaluate((el) => getComputedStyle(el).outlineStyle), "the focused action has a visible ring").toBe("solid");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("main").getByRole("link", { name: "Log in" }).first()).toBeFocused();

  const authors = page.getByRole("list", { name: "Authors of the sample" });
  await expect(authors.getByRole("listitem")).toHaveText([/Model A\s*AI/, /Model B\s*AI/, /You\s*Person/]);
  const passage = page.locator(".attr-c0").filter({ hasText: "This paper examines a single claim" });
  expect(await passage.evaluate((el) => getComputedStyle(el).backgroundColor)).not.toBe("rgba(0, 0, 0, 0)");
  await expect(passage).toHaveCSS("border-bottom-style", "solid");
  await expect(page.locator(".attr-c1").filter({ hasText: "We take the narrower reading" })).toHaveCSS("border-bottom-style", "dashed");
  await expect(passage.locator(".sr-only")).toHaveText("[Model A]");
});

test("the start page fits a 360 px phone", async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 760 });
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await loadPictures(page);
  await audit(page, "start page at 360 px");
  // The offer and the way in are on the first screen.
  await expect(page.getByRole("heading", { level: 1 })).toBeInViewport();
  await expect(page.getByRole("main").getByRole("link", { name: "Create account" }).first()).toBeInViewport();
  await page.screenshot({ path: "e2e/screenshots/mobile/landing-360.png", fullPage: true });
});

test("a server that takes no new accounts offers only the way in", async ({ page }) => {
  await flag(page, "nosignup");
  await flag(page, "nooperator");
  await flag(page, "noengine");
  await page.goto("/");
  const main = page.getByRole("main");
  await expect(main.getByRole("link", { name: "Log in" })).toHaveCount(2);
  await expect(main.getByRole("link", { name: "Create account" })).toHaveCount(0);
  await expect(main.getByText("This server is not accepting new accounts.")).toHaveCount(2);
  // No LaTeX engine: the page does not promise a PDF.
  await expect(main.getByText(/You get LaTeX, and every passage/)).toBeVisible();
  await expect(main.getByText("This server cannot build PDFs.")).toBeVisible();
  // No operator details configured: nothing stands in for them.
  const footer = page.getByRole("contentinfo");
  await expect(footer.getByRole("link", { name: "Terms of Service" })).toBeVisible();
  await expect(footer.getByText(/Operated by|@/)).toHaveCount(0);
  await expect(footer.locator("address")).toHaveCount(0);
  await audit(page, "start page, registration closed");
});

test("a signed-in person goes straight to their papers", async ({ page }) => {
  await register(page);
  await page.goto("/");
  await expect(page).toHaveURL(/\/app$/);
  await expect(page.getByRole("heading", { level: 1, name: "Papers" })).toBeVisible();
  await expect(page.getByRole("banner").getByRole("link", { name: "Working Title" })).toHaveAttribute("href", "/app");
});
