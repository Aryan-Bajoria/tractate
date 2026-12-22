import { expect, test } from "@playwright/test";
import { audit } from "./audit";
import {
  DEMO_LEAD, addDemoModel, editor, finishedPaper, openTab, register, setSpeed, showEditor, skipCookieNotice, startPaper,
} from "./helpers";

test("a failed run says what went wrong and offers to start again", async ({ page }) => {
  await setSpeed(page, 10);
  await skipCookieNotice(page);
  await register(page);
  await addDemoModel(page);
  await startPaper(page, { thesis: "This thesis makes the mock run fail [fail].", title: "A run that fails" });
  await expect(page.getByRole("heading", { name: "Run failed" })).toBeVisible({ timeout: 30_000 });
  await expect(page.getByRole("alert").filter({ hasText: "401 Unauthorized" })).toBeVisible();
  await expect(page.getByTestId("paper-status")).toHaveText("Last run failed");
  await expect(page.getByRole("list", { name: "Pipeline" }).getByRole("listitem").filter({ hasText: "(failed)" })).toHaveCount(1);
  // Versions written before the failure are kept and can be edited.
  await expect(editor(page)).not.toHaveAttribute("aria-readonly", "true");
  await page.getByRole("button", { name: "Start again" }).click();
  await expect(page.getByRole("dialog", { name: "Run settings" }).getByRole("button", { name: "Start run" })).toBeVisible();
});

test("a run can be stopped, after a confirmation", async ({ page }) => {
  await setSpeed(page, 2);
  await skipCookieNotice(page);
  await register(page);
  await addDemoModel(page);
  await startPaper(page);
  await page.getByRole("tabpanel", { name: "Activity" }).getByRole("button", { name: "Stop run" }).click();
  const confirm = page.getByRole("dialog", { name: /Stop/ });
  await confirm.getByRole("button", { name: /Stop/ }).click();
  await expect(page.getByRole("heading", { name: "Run stopped" })).toBeVisible();
  await expect(page.getByTestId("paper-status")).not.toContainText("in progress");
  await expect(editor(page)).not.toHaveAttribute("aria-readonly", "true");
});

test("typing by hand is attributed to the person, saved, and a compile error leads to its line", async ({ page }) => {
  await finishedPaper(page);
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("\n% A note added by hand. \\undefinedcommand");
  await page.mouse.move(2, 2);
  // Until the server confirms, the text is marked as not saved; "Saved" appears only afterwards.
  await expect(page.getByTestId("save-state")).toHaveText("Unsaved changes");
  await expect(page.getByTestId("author-at")).toContainText("You (not saved yet)");
  await expect(page.getByTestId("save-state")).toHaveText(/^Saved as version \d+$/, { timeout: 10_000 });
  await expect(page.getByTestId("author-at")).toHaveText(/At cursor:.*ada@example\.com\s*Person/);
  const typed = editor(page).locator(".attr-human").filter({ hasText: "A note added by hand" });
  await expect(typed).toHaveCSS("border-bottom-style", "solid");
  await expect(page.getByRole("list", { name: "Authors of this text" }).getByRole("listitem").filter({ hasText: "ada@example.com" })).toContainText("Person");

  await openTab(page, "PDF");
  const pdf = page.getByRole("tabpanel", { name: "PDF" });
  await expect(pdf.getByRole("heading", { name: "The paper did not compile" })).toBeVisible();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+Home");
  await pdf.getByRole("button", { name: /^Line 59\./ }).click();
  await expect(editor(page)).toBeFocused();
  await expect(page.getByText("Line 59, column 1", { exact: true })).toBeVisible();

  // The edit is in the history under the person's name.
  await openTab(page, "History");
  const newest = page.getByRole("list", { name: "Versions, newest first" }).getByRole("listitem").first();
  await expect(newest).toContainText("Edit by hand");
  await expect(newest).toContainText(/ada@example\.com\s*Person/);
});

test("an edit made on an outdated version is set aside, not lost and not forced", async ({ page }) => {
  await finishedPaper(page);
  const id = new URL(page.url()).pathname.split("/").pop();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("\n% typed on an outdated version");
  // Another session moves the paper on before the autosave fires.
  const status = await page.evaluate(async (paper) => (await fetch(`/api/papers/${paper}/restore`, {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ seq: 3 }),
  })).status, id);
  expect(status).toBe(200);
  const notice = page.getByRole("alert").filter({ hasText: "The paper changed before your last edit was saved" });
  await expect(notice).toBeVisible({ timeout: 10_000 });
  await expect(editor(page)).not.toContainText("typed on an outdated version");
  await expect(page.getByTestId("save-state")).toHaveText(/^Version \d+$/);
  await expect(notice.getByRole("button", { name: "Copy my unsaved text" })).toBeVisible();
  await notice.getByRole("button", { name: "Dismiss" }).click();
  await expect(notice).toHaveCount(0);
});

test("a second tab cannot overwrite a save it has not seen, even inside the ten-minute window", async ({ page }) => {
  await finishedPaper(page);
  const id = new URL(page.url()).pathname.split("/").pop();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("\n% first edit");
  await expect(page.getByTestId("save-state")).toHaveText(/^Saved as version \d+$/, { timeout: 10_000 });

  // Another tab saves on top of that edit. The server replaces the version in place: same seq, next rev.
  const other = await page.evaluate(async (paper) => {
    const { head } = await (await fetch(`/api/papers/${paper}`)).json() as { head: { seq: number; rev: number; tex: string } };
    const res = await fetch(`/api/papers/${paper}/versions`, {
      method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tex: `${head.tex}\n% from the other tab`, base_seq: head.seq, base_rev: head.rev }),
    });
    const saved = await res.json() as { seq: number; rev: number };
    return { before: [head.seq, head.rev], after: [saved.seq, saved.rev] };
  }, id);
  expect(other.before[1]).toBe(0);
  expect(other.after).toEqual([other.before[0], 1]);

  // This tab still holds rev 0. Its next save is refused and set aside instead of replacing the other tab's text.
  await page.keyboard.type("\n% typed without seeing the other tab");
  const notice = page.getByRole("alert").filter({ hasText: "The paper changed before your last edit was saved" });
  await expect(notice).toBeVisible({ timeout: 10_000 });
  await expect(editor(page)).toContainText("% from the other tab");
  await expect(editor(page)).not.toContainText("typed without seeing the other tab");

  // Having loaded the new head, this tab can save again.
  await notice.getByRole("button", { name: "Dismiss" }).click();
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("\n% after reloading");
  await expect(page.getByTestId("save-state")).toHaveText(/^Saved as version \d+$/, { timeout: 10_000 });
  const head = await page.evaluate(async (paper) => (await (await fetch(`/api/papers/${paper}`)).json() as { head: { seq: number; rev: number } }).head, id);
  expect([head.seq, head.rev]).toEqual([other.before[0], 2]);
});

test("an old version can be restored without deleting anything", async ({ page }) => {
  await finishedPaper(page);
  await openTab(page, "History");
  const versions = page.getByRole("list", { name: "Versions, newest first" }).getByRole("listitem");
  await expect(versions.first()).toContainText("Final");
  const before = await versions.count();
  await versions.filter({ hasText: "Draft Introduction" }).getByRole("button").click();
  await page.getByRole("button", { name: "Restore this version" }).click();
  const confirm = page.getByRole("dialog", { name: /^Restore version \d+\?$/ });
  await expect(confirm).toContainText("Nothing is deleted");
  await confirm.getByRole("button", { name: "Restore version" }).click();
  await expect(confirm).toBeHidden();
  await expect(versions).toHaveCount(before + 1);
  await expect(versions.first()).toContainText("Current");
  await expect(versions.first()).toContainText(/^Version \d+\s*Current\s*Restore version \d+/);
});

test("attribution survives without colour: every author has a name, a tag and its own underline", async ({ page }) => {
  await finishedPaper(page);
  const legend = page.getByRole("list", { name: "Authors of this text" }).getByRole("listitem");
  const names = await legend.allTextContents();
  expect(names.filter((n) => n.includes("demo-"))).toHaveLength(3);
  for (const name of names.filter((n) => n.includes("demo-"))) expect(name).toMatch(/AI/);
  const underlines = await page.evaluate(() => [0, 1, 2].map((i) => {
    const el = document.querySelector(`.cm-content .attr-c${i}`);
    return el ? getComputedStyle(el).borderBottomStyle : null;
  }));
  expect(new Set(underlines).size).toBe(3);
  expect(underlines).not.toContain(null);
  // The template has its own treatment, and hovering names the author in words.
  await expect(editor(page).locator(".attr-system").first()).toBeVisible();
  await editor(page).locator(".attr-c0").first().hover();
  await expect(page.locator(".cm-tooltip")).toHaveText(new RegExp(`^${DEMO_LEAD} · AI-generated$`));
});

test("with reduced motion, newly written lines are not animated", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await setSpeed(page, 4);
  await skipCookieNotice(page);
  await register(page);
  await addDemoModel(page);
  await startPaper(page);
  const fresh = editor(page).locator(".cm-fresh").first();
  await expect(fresh).toBeAttached({ timeout: 30_000 });
  await expect(fresh).toHaveCSS("animation-name", "none");
});

for (const size of [{ name: "360 px wide", width: 360, height: 740 }, { name: "200% zoom of 1440 by 900", width: 720, height: 450 }]) {
  test.describe(`reflow at ${size.name}`, () => {
    test.use({ viewport: { width: size.width, height: size.height } });
    test("every screen fits without sideways scrolling and passes the audit", async ({ page }) => {
      test.setTimeout(120_000);
      await page.goto("/login");
      await expect(page.getByRole("region", { name: "Cookies" })).toBeVisible();
      await audit(page, "login with cookie notice");
      await page.goto("/legal/privacy");
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      await audit(page, "legal");
      await finishedPaper(page);
      await audit(page, "activity");
      await showEditor(page);
      await audit(page, "editor");
      for (const tab of ["PDF", "Thinking", "Sources", "History"]) {
        await openTab(page, tab);
        await audit(page, tab);
      }
      await page.getByRole("list", { name: "Versions, newest first" }).getByRole("button").nth(1).click();
      await page.getByText(/^Changes from version \d+$/).click();
      await expect(page.locator("div.diff")).toBeVisible();
      await audit(page, "history diff");
      await page.getByRole("button", { name: "Iterate" }).click();
      await audit(page, "iterate dialog");
      await page.keyboard.press("Escape");
      for (const [link, heading] of [["Papers", "Papers"], ["Models", "Models"], ["Account", "Account"]] as const) {
        await page.getByRole("link", { name: link, exact: true }).click();
        await expect(page.getByRole("heading", { level: 1, name: heading })).toBeVisible();
        await audit(page, link);
      }
      await page.getByRole("link", { name: "Papers", exact: true }).click();
      await page.getByRole("link", { name: "New paper" }).click();
      await expect(page.getByRole("heading", { level: 1, name: "New paper" })).toBeVisible();
      await audit(page, "new paper");
    });
  });
}
