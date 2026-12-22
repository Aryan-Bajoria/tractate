import { expect, test, type Page } from "@playwright/test";
import { finishedPaper, openTab } from "./helpers";

// Re-shoots the product pictures shown on the landing page. Opt-in, because the files are committed: `npm run shots`.
test.skip(!process.env.LANDING_SHOTS, "set LANDING_SHOTS=1 to re-shoot the landing page pictures");
test.use({ viewport: { width: 1360, height: 860 }, deviceScaleFactor: 2 });

const WIDTH = 1360;
const HEIGHT = 860;
const out = (name: string) => `src/assets/landing/${name}.png`;

/** The top of the side panel alone: everything right of the divider. */
async function sidePanel(page: Page, name: string): Promise<void> {
  const divider = await page.getByRole("separator").boundingBox();
  if (!divider) throw new Error("The workspace has no divider at this width.");
  const x = divider.x + divider.width;
  await page.screenshot({ path: out(name), clip: { x, y: divider.y, width: WIDTH - x, height: 620 } });
}

test("landing page pictures", async ({ page }) => {
  test.setTimeout(120_000);
  await finishedPaper(page);
  // The header carries the mock's product name, so every picture starts below it.
  const header = await page.getByRole("banner").boundingBox();
  const top = header?.height ?? 0;
  await page.mouse.move(WIDTH / 2, HEIGHT - 4);
  await page.screenshot({ path: out("workspace"), clip: { x: 0, y: top, width: WIDTH, height: HEIGHT - top } });

  await openTab(page, "Thinking");
  await expect(page.getByRole("heading", { name: "Positions" })).toBeVisible();
  await sidePanel(page, "thinking");

  // A close-up of one record, with its abstract open.
  await openTab(page, "Sources");
  const record = page.getByRole("tabpanel", { name: "Sources" }).getByRole("listitem").first();
  await record.locator("summary").click();
  const box = await record.boundingBox();
  if (!box) throw new Error("The Sources tab lists no record.");
  await page.screenshot({ path: out("source"), clip: { x: box.x - 16, y: box.y - 4, width: box.width + 32, height: box.height + 8 } });

  await openTab(page, "History");
  await page.getByRole("button", { name: /Revise Analysis after review/ }).click();
  await page.getByText(/^Changes from version/).click();
  await expect(page.locator("div.diff ins").first()).toBeVisible();
  await sidePanel(page, "history");
});
