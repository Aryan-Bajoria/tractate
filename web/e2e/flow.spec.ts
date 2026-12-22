import { expect, test, type Locator, type Page } from "@playwright/test";
import { audit } from "./audit";
import {
  DEMO_LEAD, EMAIL, PASSWORD, THESIS, addDemoModel, editor, openTab, register, setSpeed, skipCookieNotice, startPaper, waitForRunToFinish,
} from "./helpers";

test("a thesis becomes an attributed paper with a history, and can be iterated", async ({ page }) => {
  await setSpeed(page, 10);
  await skipCookieNotice(page);
  await register(page);
  await addDemoModel(page);
  await startPaper(page);

  // While the models write, the text follows them and cannot be edited.
  await expect(page.getByText(/^Read-only while the run is active/)).toBeVisible();
  await expect(editor(page)).toHaveAttribute("aria-readonly", "true");
  await expect(page.getByRole("button", { name: "Iterate" })).toHaveCount(0);
  await waitForRunToFinish(page);
  await expect(page.getByText(/^Version \d+ is ready: [\d,]+ words and \d+ citations\.$/)).toBeVisible();
  await expect(editor(page)).not.toHaveAttribute("aria-readonly", "true");

  // The editor shows who wrote what: a tint and an underline per author, a named legend, and the author at the cursor.
  const legend = page.getByRole("list", { name: "Authors of this text" });
  await expect(legend.getByRole("listitem").filter({ hasText: DEMO_LEAD })).toContainText(/AI\s*\d+%/);
  await expect(legend.getByRole("listitem").filter({ hasText: "Template" })).toContainText(/\d+%/);
  await expect(page.getByText("Highlighted text is AI-generated. Check it before you rely on it.")).toBeVisible();
  const written = editor(page).locator(".attr-c0.attr-l0").filter({ hasText: "This paper examines a single claim" });
  await written.scrollIntoViewIfNeeded();
  await expect(written).toHaveCSS("background-color", "rgb(211, 228, 255)");
  await expect(written).toHaveCSS("border-bottom-style", "solid");
  await written.click();
  await expect(page.getByTestId("author-at")).toHaveText(new RegExp(`Under pointer:.*${DEMO_LEAD}\\s*AI`));
  await page.mouse.move(2, 2);
  await expect(page.getByTestId("author-at")).toHaveText(new RegExp(`At cursor:.*${DEMO_LEAD}\\s*AI`));
  await editor(page).getByText("\\documentclass").click();
  await page.mouse.move(2, 2);
  await expect(page.getByTestId("author-at")).toHaveText(/At cursor:.*Template/);

  // Turning the highlighting off leaves the text and removes the tint.
  await page.getByLabel("Show authors").uncheck();
  await expect(written).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await page.getByLabel("Show authors").check();

  // The thinking is kept: position memos, critiques, plans, reviews.
  await openTab(page, "Thinking");
  const thinking = page.getByRole("tabpanel", { name: "Thinking" });
  for (const kind of ["Positions", "Plans", "Reviews", "Editorial"]) {
    await expect(thinking.getByRole("heading", { name: kind, exact: true })).toBeVisible();
  }
  await expect(thinking.getByText("AI", { exact: true }).first()).toBeVisible();

  // Sources are listed with whether the text cites them.
  await openTab(page, "Sources");
  await expect(page.getByRole("tabpanel", { name: "Sources" }).getByText("Cited in the text").first()).toBeVisible();

  // History lists every version with its author, and shows a diff.
  await openTab(page, "History");
  const versions = page.getByRole("list", { name: "Versions, newest first" }).getByRole("listitem");
  await expect(versions.first()).toContainText("Final");
  const before = await versions.count();
  expect(before).toBeGreaterThan(6);
  await expect(versions.first()).toContainText(new RegExp(`${DEMO_LEAD}\\s*AI`));
  await versions.filter({ hasText: "Revise Analysis after review" }).getByRole("button").click();
  await expect(page.getByRole("textbox", { name: /^LaTeX source of version \d+, read-only$/ })).toBeVisible();
  await page.getByText(/^Changes from version \d+$/).click();
  const history = page.getByRole("tabpanel", { name: "History" });
  await expect(history.getByText(/\d+ words? added, \d+ words? removed/)).toBeVisible();
  await expect(history.locator(".diff ins").first()).toBeVisible();
  await expect(history.locator(".diff del").first()).toBeVisible();
  await expect(history.locator(".diff ins").first()).toHaveCSS("text-decoration-line", "underline");
  await expect(history.locator(".diff del").first()).toHaveCSS("text-decoration-line", "line-through");
  await audit(page, "history diff");

  // Iterate on the finished paper.
  await page.getByRole("button", { name: "Iterate" }).click();
  const dialog = page.getByRole("dialog", { name: "Iterate on the paper" });
  await dialog.getByLabel("Instruction").fill("   ");
  await dialog.getByRole("button", { name: "Start iteration" }).click();
  await expect(dialog.getByText("Write an instruction for the models.")).toBeVisible();
  await dialog.getByLabel("What to change").selectOption({ label: "Section: Analysis" });
  await dialog.getByLabel("Instruction").fill("Shorten this by a third and keep every citation.");
  await dialog.getByRole("button", { name: "Start iteration" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("tab", { name: "Activity" })).toHaveAttribute("aria-selected", "true");
  await waitForRunToFinish(page);
  await openTab(page, "History");
  await expect(versions).toHaveCount(before + 1);
  await expect(versions.first()).toContainText("Current");

  // The paper is listed, and signing out ends the session.
  await page.getByRole("link", { name: "Back to papers" }).click();
  await expect(page.getByRole("link", { name: "A narrow reading of the claim" })).toBeVisible();
  await page.getByRole("button", { name: "Sign out" }).click();
  await expect(page).toHaveURL(/\/login$/);
  await page.goto("/app");
  await expect(page).toHaveURL(/\/login$/);
});

/** Presses Tab until `target` has focus, so the test fails if the control is not in the tab order. */
async function tabTo(page: Page, target: Locator, shift = false): Promise<void> {
  for (let i = 0; i < 80; i++) {
    if (await target.evaluate((el) => el === document.activeElement, undefined, { timeout: 2000 })) break;
    await page.keyboard.press(shift ? "Shift+Tab" : "Tab");
  }
  await expect(target).toBeFocused();
  const ring = await target.evaluate((el) => {
    const marked = el.matches("input[type=radio].sr-only") ? el.closest("label") ?? el : el.closest(".cm-editor") ?? el;
    const style = getComputedStyle(marked);
    return style.outlineStyle !== "none" && parseFloat(style.outlineWidth) >= 2;
  });
  expect(ring, "the focused control shows a focus ring").toBe(true);
}

test("the main flow works with the keyboard alone", async ({ page }) => {
  test.setTimeout(120_000);
  const key = page.keyboard;
  await setSpeed(page, 10);
  await page.goto("/register");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();

  // The skip link is the first stop and moves focus to the content.
  await key.press("Tab");
  await expect(page.getByRole("link", { name: "Skip to content" })).toBeFocused();
  await expect(page.getByRole("link", { name: "Skip to content" })).toBeInViewport();
  await key.press("Enter");
  await expect(page.getByRole("main")).toBeFocused();

  // The cookie notice does not trap or block: it is dismissed from the keyboard.
  await tabTo(page, page.getByRole("region", { name: "Cookies" }).getByRole("button", { name: "OK" }), true);
  await key.press("Enter");
  await expect(page.getByRole("region", { name: "Cookies" })).toHaveCount(0);

  await tabTo(page, page.getByLabel("Email", { exact: true }));
  await key.type(EMAIL);
  await tabTo(page, page.getByLabel("Password"));
  await key.type(PASSWORD);
  await tabTo(page, page.getByLabel(/I agree to the Terms of Service/));
  await key.press("Space");
  await tabTo(page, page.getByLabel(/or older/));
  await key.press("Space");
  await expect(page.getByLabel("Email me product updates")).not.toBeChecked();
  await tabTo(page, page.getByRole("button", { name: "Create account" }));
  await key.press("Enter");
  await expect(page.getByRole("heading", { level: 1, name: "Papers" })).toBeVisible();

  await tabTo(page, page.getByRole("link", { name: "Models", exact: true }));
  await key.press("Enter");
  await tabTo(page, page.getByRole("button", { name: "Add the demo models" }));
  await key.press("Enter");
  await expect(page.getByLabel("Name shown as author of demo-c")).toBeVisible();

  await tabTo(page, page.getByRole("link", { name: "Papers", exact: true }), true);
  await key.press("Enter");
  await tabTo(page, page.getByRole("link", { name: "New paper" }));
  await key.press("Enter");
  await expect(page.getByRole("main")).toBeFocused();
  await tabTo(page, page.getByLabel("Thesis"));
  await key.type(THESIS);
  await tabTo(page, page.getByRole("button", { name: "Start writing" }));
  await key.press("Enter");
  await waitForRunToFinish(page);

  // Tabs move with the arrow keys; one Tab stop for the whole list.
  await tabTo(page, page.getByRole("tab", { name: "Activity" }));
  await key.press("ArrowRight");
  await expect(page.getByRole("tab", { name: "Thinking" })).toBeFocused();
  await key.press("End");
  await expect(page.getByRole("tab", { name: "History" })).toHaveAttribute("aria-selected", "true");
  const row = page.getByRole("list", { name: "Versions, newest first" }).getByRole("button").nth(2);
  await tabTo(page, row);
  await key.press("Enter");
  await expect(page.getByRole("heading", { name: /^Version \d+$/ })).toBeFocused();
  await tabTo(page, page.getByRole("radio", { name: "Text" }));
  await key.press("ArrowRight");
  await expect(page.getByRole("tabpanel", { name: "History" }).locator("div.diff")).toBeVisible();
  await tabTo(page, page.getByRole("button", { name: "All versions" }), true);
  await key.press("Enter");
  await expect(row).toBeFocused();

  // The split between editor and side panel can be resized without a pointer.
  const separator = page.getByRole("separator", { name: "Resize the editor and the side panel" });
  await tabTo(page, separator, true);
  const width = Number(await separator.getAttribute("aria-valuenow"));
  await key.press("ArrowLeft");
  expect(Number(await separator.getAttribute("aria-valuenow"))).toBeLessThan(width);

  // The editor takes typing and Ctrl+S, and Tab leaves it again.
  await tabTo(page, editor(page), true);
  await key.press("ControlOrMeta+End");
  await key.type("% typed from the keyboard");
  await expect(page.getByTestId("save-state")).toHaveText("Unsaved changes");
  await key.press("ControlOrMeta+s");
  await expect(page.getByTestId("save-state")).toHaveText(/^Saved as version \d+$/);
  await key.press("Tab");
  await expect(editor(page)).not.toBeFocused();

  // A dialog keeps focus inside, closes on Escape and gives focus back to the button that opened it.
  const iterate = page.getByRole("button", { name: "Iterate" });
  await tabTo(page, iterate, true);
  await key.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Iterate on the paper" });
  await expect(dialog).toBeVisible();
  for (let i = 0; i < 25; i++) {
    await key.press("Tab");
    expect(await page.evaluate(() => document.activeElement?.closest("dialog") !== null || document.activeElement === document.body)).toBe(true);
  }
  await key.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(iterate).toBeFocused();
  await key.press("Enter");
  await tabTo(page, dialog.getByLabel("Instruction"));
  await key.type("Tighten the conclusion.");
  await tabTo(page, dialog.getByRole("button", { name: "Start iteration" }));
  await key.press("Enter");
  await expect(dialog).toBeHidden();
  await waitForRunToFinish(page);

  // Export is a menu of plain links.
  await tabTo(page, page.getByRole("button", { name: "Export" }), true);
  await key.press("Enter");
  await expect(page.getByRole("link", { name: "LaTeX source (.tex)" })).toBeVisible();
  await key.press("Escape");
  await expect(page.getByRole("link", { name: "LaTeX source (.tex)" })).toBeHidden();
  await expect(page.getByRole("button", { name: "Export" })).toBeFocused();

  await tabTo(page, page.getByRole("button", { name: "Sign out" }), true);
  await key.press("Enter");
  await expect(page).toHaveURL(/\/login$/);
});
