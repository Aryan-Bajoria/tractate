import { expect, test, type Page } from "@playwright/test";
import { audit } from "../e2e/audit";
import {
  DEMO_LEAD, PASSWORD, addDemoModel, editor, loadPictures, openTab, startPaper, waitForRunToFinish,
} from "../e2e/helpers";

const THESIS = "Language models that can call external tools make fewer factual errors in chemistry than models that cannot.";

/** The stored LaTeX of the open paper. The editor draws only the lines near where it is scrolled to. */
async function storedTex(page: Page): Promise<string> {
  const id = new URL(page.url()).pathname.split("/").pop() ?? "";
  const detail = (await (await page.request.get(`/api/papers/${id}`)).json()) as { head: { tex: string } };
  return detail.head.tex;
}

async function signUp(page: Page, email: string): Promise<void> {
  await page.goto("/register");
  await page.getByLabel("Email", { exact: true }).fill(email);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByLabel(/I agree to the Terms of Service/).check();
  await page.getByLabel(/or older/).check();
  await page.getByRole("button", { name: "Create account" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Papers" })).toBeVisible();
}

test("a thesis becomes a cited, attributed PDF that can be edited, iterated and exported", async ({ page }) => {
  const offSite: string[] = [];
  page.on("request", (r) => {
    if (!/^(http:\/\/127\.0\.0\.1:8791|data:|blob:|chrome-extension:)/.test(r.url())) offSite.push(r.url());
  });

  await signUp(page, "writer@example.com");
  await addDemoModel(page);
  await startPaper(page, { thesis: THESIS, title: "" });
  await waitForRunToFinish(page);

  // Every model's text is highlighted and counted.
  const legend = page.getByRole("list", { name: "Authors of this text" });
  for (const model of [DEMO_LEAD, "demo-b", "demo-c"]) {
    await expect(legend.getByRole("listitem").filter({ hasText: model })).toContainText(/AI\s*\d+%/);
  }
  expect(await storedTex(page)).toContain("\\section{Introduction}");
  await expect(editor(page)).toContainText("\\documentclass");

  // The final version compiles to a real PDF with the citations resolved.
  await openTab(page, "PDF");
  const pdfLink = page.getByRole("link", { name: "Open the PDF in a new tab" });
  await expect(pdfLink).toBeVisible({ timeout: 60_000 });
  const pdf = await page.request.get((await pdfLink.getAttribute("href")) ?? "");
  expect(pdf.headers()["content-type"]).toBe("application/pdf");
  expect((await pdf.body()).subarray(0, 5).toString()).toBe("%PDF-");

  await openTab(page, "Sources");
  const sources = page.getByRole("tabpanel", { name: "Sources" });
  await expect(sources.getByText("Cited in the text").first()).toBeVisible();
  await expect(sources.getByRole("link", { name: /^doi:10\./ }).first()).toBeVisible();

  await openTab(page, "Thinking");
  const thinking = page.getByRole("tabpanel", { name: "Thinking" });
  for (const kind of ["Positions", "Critiques", "Plans", "Reviews"]) {
    await expect(thinking.getByRole("heading", { name: kind, exact: true })).toBeVisible();
  }

  await openTab(page, "History");
  const versions = page.getByRole("list", { name: "Versions, newest first" }).getByRole("listitem");
  await expect(versions.first()).toContainText("Final");
  const written = await versions.count();
  expect(written).toBeGreaterThan(6);
  await audit(page, "finished paper on the real server");

  // Every export format the server offers downloads as a non-empty file.
  await page.getByRole("button", { name: "Export" }).click();
  const links = page.getByRole("list", { name: "Export formats" }).getByRole("link");
  const hrefs = await links.evaluateAll((all) => all.map((a) => a.getAttribute("href") ?? ""));
  expect(hrefs.length).toBeGreaterThanOrEqual(5);
  for (const href of hrefs) {
    const file = await page.request.get(href);
    expect(file.status(), href).toBe(200);
    expect((await file.body()).length, href).toBeGreaterThan(200);
    expect(file.headers()["content-disposition"], href).toContain("attachment");
  }
  await page.keyboard.press("Escape");

  // A person's edit is saved as their own version.
  await editor(page).click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type("\n% Checked by hand.");
  await expect(page.getByTestId("save-state")).toHaveText(/^Saved as version \d+$/, { timeout: 15_000 });
  await expect(versions).toHaveCount(written + 1);
  await expect(versions.first()).not.toContainText("AI");

  // The models can be sent back to one section.
  await page.getByRole("button", { name: "Iterate" }).click();
  const dialog = page.getByRole("dialog", { name: "Iterate on the paper" });
  await dialog.getByLabel("What to change").selectOption({ label: "Section: Introduction" });
  await dialog.getByLabel("Instruction").fill("Open with the strongest piece of evidence.");
  await dialog.getByRole("button", { name: "Start iteration" }).click();
  await waitForRunToFinish(page);
  await openTab(page, "History");
  await expect(versions.first()).toContainText("Final");
  expect(await versions.count()).toBeGreaterThan(written + 1);
  const revised = await storedTex(page);
  expect(revised).toContain("Open with the strongest piece of evidence.");
  expect(revised).toContain("% Checked by hand.");

  expect(offSite, "requests to other sites").toEqual([]);
});

test("the start page loads whole under the server's content security policy", async ({ page }) => {
  const blocked: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error" && !m.text().includes("401")) blocked.push(m.text());
  });
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Several models write one paper from your thesis");
  await loadPictures(page);
  expect((await page.request.get("/favicon.svg")).headers()["content-type"]).toContain("image/svg+xml");
  await audit(page, "start page on the real server");
  expect(blocked, "console errors, such as content the policy refused").toEqual([]);
});

test("only the sign-in cookie is set, and an account can be exported and deleted", async ({ page, context }) => {
  await page.goto("/legal/privacy");
  await expect(page.getByRole("heading", { level: 1, name: "Privacy Policy" })).toBeVisible();
  expect(await context.cookies(), "no cookie before signing in").toEqual([]);
  await audit(page, "privacy policy on the real server");

  await signUp(page, "leaver@example.com");
  const cookies = await context.cookies();
  expect(cookies.map((c) => c.name)).toEqual(["sid"]);
  expect(cookies[0]).toMatchObject({ httpOnly: true, sameSite: "Lax" });

  await page.getByRole("link", { name: "Account", exact: true }).click();
  const exportLink = page.getByRole("link", { name: "Export my data" });
  await expect(exportLink).toHaveAttribute("download", "");
  const data = await (await page.request.get((await exportLink.getAttribute("href")) ?? "")).text();
  expect(JSON.parse(data).account.email).toBe("leaver@example.com");
  expect(data).not.toContain("password");

  await page.getByLabel("Password", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "Delete account" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete account" }).click();
  await expect(page).toHaveURL(/\/(login|register)?$/);
  expect(await context.cookies()).toEqual([]);

  await page.goto("/login");
  await page.getByLabel("Email").fill("leaver@example.com");
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Log in" }).click();
  await expect(page.getByRole("alert")).toContainText(/email or password/i);
});
