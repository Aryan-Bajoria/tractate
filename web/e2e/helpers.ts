import { expect, type Locator, type Page } from "@playwright/test";

export const EMAIL = "ada@example.com";
/** The first demo model; the mock labels demo models with their ids, and the first enabled model leads a run. */
export const DEMO_LEAD = "demo-a";
export const PASSWORD = "correct horse battery";
export const THESIS =
  "Replicated evidence supports the claim only in a narrow form, and the best-known critique narrows it further without defeating it.";

/** Makes the mock's scripted run play `speed` times faster than real time. */
export async function setSpeed(page: Page, speed: number): Promise<void> {
  await page.addInitScript((value) => localStorage.setItem("mock:speed", String(value)), speed);
}

/** Pre-answers the cookie notice, for tests that are not about it. */
export async function skipCookieNotice(page: Page): Promise<void> {
  await page.addInitScript(() => {
    if (!localStorage.getItem("cookie-choice")) {
      localStorage.setItem("cookie-choice", JSON.stringify({ choice: "acknowledged", at: "2026-12-22T00:00:00.000Z" }));
    }
  });
}

/** Scrolls every picture into view, so the lazily loaded ones are fetched and decoded. */
export async function loadPictures(page: Page): Promise<void> {
  for (const img of await page.getByRole("img").all()) {
    await img.scrollIntoViewIfNeeded();
    await expect.poll(() => img.evaluate((el: HTMLImageElement) => el.complete && el.naturalWidth > 0)).toBe(true);
  }
  await page.evaluate(() => window.scrollTo(0, 0));
}

export async function register(page: Page): Promise<void> {
  await page.goto("/register");
  await page.getByLabel("Email", { exact: true }).fill(EMAIL);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByLabel(/I agree to the Terms of Service/).check();
  await page.getByLabel(/or older/).check();
  await page.getByRole("button", { name: "Create account" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Papers" })).toBeVisible();
}

export async function addDemoModel(page: Page): Promise<void> {
  await page.getByRole("link", { name: "Models", exact: true }).click();
  await page.getByRole("button", { name: "Add the demo models" }).click();
  await expect(page.getByRole("heading", { name: "Offline demo" })).toBeVisible();
  await expect(page.getByLabel("Name shown as author of demo-c")).toHaveValue("demo-c");
}

export const providerCard = (page: Page, name: string): Locator =>
  page.getByRole("listitem").filter({ has: page.getByRole("heading", { name, exact: true }) });

/** Adds a provider from a preset and the given model ids, each with a display label. */
export async function addProvider(page: Page, preset: string, models: [id: string, label: string][], key?: string): Promise<void> {
  await page.getByRole("button", { name: "Add provider" }).click();
  const dialog = page.getByRole("dialog", { name: "Add a provider" });
  await dialog.getByLabel(new RegExp(`^${preset}`)).check();
  if (key) await dialog.getByLabel(/^API key/).fill(key);
  await dialog.getByRole("button", { name: "Add provider" }).click();
  await expect(dialog).toBeHidden();
  const card = providerCard(page, preset);
  for (const [id, label] of models) {
    await card.getByLabel("Add a model by its id").fill(id);
    await card.getByRole("button", { name: "Add model" }).click();
    const name = card.getByLabel(`Name shown as author of ${id}`);
    await name.fill(label);
    await name.blur();
    await expect(name).toBeEnabled();
    await expect(name).toHaveValue(label);
  }
}

interface PaperOptions {
  thesis?: string;
  title?: string;
  lead?: string;
}

export async function startPaper(page: Page, { thesis = THESIS, title = "A narrow reading of the claim", lead }: PaperOptions = {}): Promise<void> {
  await page.getByRole("link", { name: "Papers", exact: true }).click();
  await page.getByRole("link", { name: "New paper" }).click();
  await page.getByLabel("Thesis").fill(thesis);
  await page.getByLabel(/^Title/).fill(title);
  if (lead) await page.getByLabel("Lead model").selectOption({ label: lead });
  await page.getByRole("button", { name: "Start writing" }).click();
  await expect(page).toHaveURL(/\/app\/p\/[^/]+\?tab=activity/);
}

export async function waitForRunToFinish(page: Page): Promise<void> {
  await expect(page.getByRole("heading", { name: "Run finished" })).toBeVisible({ timeout: 60_000 });
  await expect(page.getByTestId("paper-status")).toHaveText("Ready");
}

export const editor = (page: Page): Locator => page.getByRole("textbox", { name: "LaTeX source, main.tex" });

export async function openTab(page: Page, name: string): Promise<void> {
  await page.getByRole("tab", { name, exact: true }).click();
  await expect(page.getByRole("tab", { name, exact: true })).toHaveAttribute("aria-selected", "true");
}

/** Opens the Editor tab where the workspace is stacked (narrow screens); a no-op on the split layout. */
export async function showEditor(page: Page): Promise<void> {
  const tab = page.getByRole("tab", { name: "Editor", exact: true });
  if (await tab.count()) await tab.click();
  await expect(editor(page)).toBeVisible();
}

/** Registers, adds the demo models, and writes one paper from a thesis. */
export async function finishedPaper(page: Page, speed = 10): Promise<void> {
  await setSpeed(page, speed);
  await skipCookieNotice(page);
  await register(page);
  await addDemoModel(page);
  await startPaper(page);
  await waitForRunToFinish(page);
}
