import { expect, test } from "@playwright/test";
import { audit } from "./audit";
import {
  EMAIL, addDemoModel, addProvider, editor, loadPictures, openTab, providerCard, register, setSpeed, showEditor, startPaper, waitForRunToFinish,
} from "./helpers";

const VIEWPORTS = [
  { name: "desktop", width: 1440, height: 900 },
  { name: "mobile", width: 390, height: 844 },
] as const;

for (const viewport of VIEWPORTS) {
  test.describe(`screens at ${viewport.width}x${viewport.height}`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height } });
    test.setTimeout(240_000);

    test("every screen", async ({ page }) => {
      const mobile = viewport.name === "mobile";
      let n = 0;
      const shot = async (name: string, fullPage = false) => {
        await audit(page, `${viewport.name} ${name}`);
        await page.screenshot({ path: `e2e/screenshots/${viewport.name}/${String(++n).padStart(2, "0")}-${name}.png`, fullPage });
      };
      await setSpeed(page, 5);

      // Signed out
      await page.goto("/");
      await expect(page.getByRole("heading", { level: 1 })).toContainText("Several models write one paper");
      await expect(page.getByRole("region", { name: "Cookies" })).toBeVisible();
      await shot("landing-with-cookie-notice");
      await page.getByRole("region", { name: "Cookies" }).getByRole("button", { name: "OK" }).click();
      await loadPictures(page);
      await shot("landing", true);
      await page.getByRole("main").getByRole("link", { name: "Log in" }).first().click();
      await expect(page.getByRole("heading", { level: 1 })).toContainText("Log in");
      await shot("login");

      await page.goto("/register");
      await page.getByLabel("Email", { exact: true }).fill(EMAIL);
      await page.getByLabel("Password").fill("short");
      await page.getByRole("button", { name: "Create account" }).click();
      await expect(page.getByText("Tick both boxes above")).toBeVisible();
      await shot("register-with-errors", true);
      await page.goto("/legal/privacy");
      await expect(page.getByRole("heading", { level: 1, name: "Privacy Policy" })).toBeVisible();
      await shot("legal", true);
      await page.goto("/unsubscribe?token=demo");
      await expect(page.getByText("You will no longer receive")).toBeVisible();
      await shot("unsubscribe");
      await page.goto("/nowhere");
      await expect(page.getByRole("heading", { name: "Page not found" })).toBeVisible();
      await shot("not-found");

      // Setting up
      await register(page);
      await shot("papers-empty");
      await page.getByRole("link", { name: "Models", exact: true }).click();
      await expect(page.getByText("No providers yet")).toBeVisible();
      await shot("models-empty");
      await page.getByRole("button", { name: "Add provider" }).click();
      await page.getByRole("dialog").getByLabel(/^Anthropic/).check();
      await shot("add-provider-dialog");
      await page.keyboard.press("Escape");
      await addProvider(page, "Anthropic", [["mock-large", "Model A"], ["mock-fast", "Model B"]], "sk-mock-key-1234");
      await addProvider(page, "Ollama", [["mock-local-8b", "Local 8B"]]);
      await addDemoModel(page);
      await providerCard(page, "Anthropic").getByRole("button", { name: "Test connection" }).click();
      await expect(page.getByText("Connected.")).toBeVisible();
      await shot("models", true);

      await page.getByRole("link", { name: "Papers", exact: true }).click();
      await page.getByRole("link", { name: "New paper" }).click();
      await page.getByLabel("Thesis").fill("Replicated evidence supports the claim only in a narrow form.");
      await shot("new-paper", true);

      // A run in progress
      await startPaper(page, { lead: "Model A" });
      await expect(page.getByRole("listitem").filter({ hasText: "Draft" }).first()).toHaveAttribute("aria-current", "step", { timeout: 30_000 });
      await expect(page.getByText(/saved version \d+: Draft Introduction/)).toBeVisible();
      await shot("workspace-run-in-progress");
      if (mobile) {
        await showEditor(page);
        await shot("workspace-editor-read-only");
        await openTab(page, "Activity");
      }
      await waitForRunToFinish(page);
      await page.waitForTimeout(3000); // let the "just changed" markers fade
      await shot("workspace-activity-finished");

      // The finished paper
      await openTab(page, "PDF");
      await expect(page.getByText(/compiled in/)).toBeVisible();
      await shot("workspace-pdf");
      if (mobile) {
        await showEditor(page);
        await shot("workspace-editor");
      }
      await openTab(page, "Thinking");
      await expect(page.getByRole("heading", { name: "Positions" })).toBeVisible();
      await shot("workspace-thinking");
      await openTab(page, "Sources");
      await expect(page.getByText("Cited in the text").first()).toBeVisible();
      await page.getByRole("tabpanel", { name: "Sources" }).locator("summary").first().click();
      await shot("workspace-sources");
      await openTab(page, "History");
      await expect(page.getByRole("button", { name: /Version 1\b/ })).toBeVisible();
      await shot("workspace-history");
      await page.getByRole("button", { name: /Revise Analysis after review/ }).click();
      await expect(page.getByRole("textbox", { name: /LaTeX source of version \d+, read-only/ })).toBeVisible();
      await shot("workspace-history-version");
      await page.getByText(/^Changes from version/).click();
      await expect(page.locator(".diff ins").first()).toBeVisible();
      await shot("workspace-history-diff");

      await page.getByRole("button", { name: "Iterate" }).click();
      await page.getByLabel("Instruction").fill("Shorten this by a third and keep every citation.");
      await shot("iterate-dialog");
      await page.keyboard.press("Escape");
      await page.getByRole("button", { name: "Export" }).click();
      await expect(page.getByRole("link", { name: "LaTeX source (.tex)" })).toBeVisible();
      await shot("export-menu");
      await page.keyboard.press("Escape");

      // Editing by hand, and a compile error
      await showEditor(page);
      await editor(page).click();
      await page.keyboard.press("ControlOrMeta+End");
      await page.keyboard.type("\n% A note added by hand. \\undefinedcommand");
      await expect(page.getByTestId("save-state")).toContainText("Saved as version", { timeout: 10_000 });
      await shot("workspace-edited-by-hand");
      await openTab(page, "PDF");
      await expect(page.getByRole("heading", { name: "The paper did not compile" })).toBeVisible();
      await expect(page.getByText(/Version \d+ did not compile/)).toBeVisible();
      await shot("workspace-pdf-compile-error");

      // A failed run
      await startPaper(page, { thesis: "This thesis makes the mock run fail [fail].", title: "A run that fails", lead: "Model A" });
      await expect(page.getByRole("heading", { name: "Run failed" })).toBeVisible({ timeout: 30_000 });
      await shot("workspace-run-failed");

      // Lists and settings
      await page.getByRole("link", { name: "Papers", exact: true }).click();
      await expect(page.getByRole("link", { name: "A run that fails" })).toBeVisible();
      await shot("papers");
      await page.getByRole("button", { name: "Delete A run that fails" }).click();
      await expect(page.getByRole("dialog", { name: "Delete this paper?" })).toBeVisible();
      await shot("delete-paper-dialog");
      await page.getByRole("button", { name: "Keep paper" }).click();
      await page.getByRole("link", { name: "Account", exact: true }).click();
      await expect(page.getByRole("heading", { name: "Delete account" })).toBeVisible();
      await shot("account", true);

      // Operator variants: analytics configured, and no LaTeX engine
      await page.evaluate(() => {
        localStorage.removeItem("cookie-choice");
        localStorage.setItem("mock:analytics", "1");
        localStorage.setItem("mock:noengine", "1");
      });
      await page.goto("/legal/cookies");
      await expect(page.getByRole("button", { name: "Allow analytics" })).toBeVisible();
      await expect(page.getByRole("heading", { level: 1, name: "Cookie Policy" })).toBeVisible();
      await shot("cookie-notice-with-analytics");
      await page.getByRole("button", { name: "Essential only" }).click();
      await page.goto("/app");
      await page.getByRole("link", { name: "A narrow reading of the claim" }).click();
      await openTab(page, "PDF");
      await expect(page.getByRole("heading", { name: "This server cannot render PDFs" })).toBeVisible();
      await shot("workspace-pdf-no-engine");
    });
  });
}
