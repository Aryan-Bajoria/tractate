import { expect, type Page } from "@playwright/test";

/**
 * A hand-written accessibility check run on every screen the suite visits.
 * It covers what can be decided from the DOM: names, labels, alt text, a single
 * h1, unique ids and target size. Contrast is covered by src/lib/contrast.test.ts.
 */
export async function audit(page: Page, screen: string): Promise<void> {
  const problems = await page.evaluate(() => {
    const out: string[] = [];
    const visible = (el: Element) => {
      const box = el.getBoundingClientRect();
      const style = getComputedStyle(el);
      return box.width > 0 && box.height > 0 && style.visibility !== "hidden" && !el.closest("[hidden], [inert]");
    };
    const describe = (el: Element) => `<${el.tagName.toLowerCase()}${el.id ? `#${el.id}` : ""}> "${(el.textContent ?? "").trim().slice(0, 40)}"`;
    const byIds = (ids: string | null) => (ids ?? "").split(/\s+/).map((id) => document.getElementById(id)?.textContent ?? "").join(" ").trim();
    const name = (el: Element) =>
      (el.getAttribute("aria-label") ?? "").trim() || byIds(el.getAttribute("aria-labelledby"))
      || ((el as HTMLInputElement).labels ? [...((el as HTMLInputElement).labels ?? [])].map((l) => l.textContent ?? "").join(" ").trim() : "")
      || (el.textContent ?? "").trim() || (el.getAttribute("title") ?? "").trim();
    // CodeMirror's own search panel is third-party markup and is not covered by this audit.
    const ours = (el: Element) => !el.closest(".cm-panels");

    for (const img of document.querySelectorAll("img")) if (!img.hasAttribute("alt")) out.push(`image without alt: ${img.src}`);
    for (const el of document.querySelectorAll("svg")) {
      if (visible(el) && el.getAttribute("aria-hidden") !== "true" && !name(el)) out.push(`icon neither hidden nor named: ${describe(el.parentElement ?? el)}`);
    }
    for (const el of document.querySelectorAll("input:not([type=hidden]), select, textarea")) {
      if (visible(el) && ours(el) && !name(el)) out.push(`form control without a label: ${describe(el)} name=${el.getAttribute("name")}`);
    }
    for (const el of document.querySelectorAll("button, a[href], [role=tab], summary")) {
      if (visible(el) && ours(el) && !name(el)) out.push(`control without a name: ${el.outerHTML.slice(0, 120)}`);
    }
    for (const el of document.querySelectorAll("iframe")) if (!el.title) out.push("iframe without a title");
    for (const el of document.querySelectorAll("dialog[open], [role=dialog]")) if (!name(el) && !el.getAttribute("aria-labelledby")) out.push("dialog without a name");

    const h1 = [...document.querySelectorAll("h1")].filter(visible);
    if (h1.length !== 1) out.push(`expected one h1, found ${h1.length}`);
    if (!document.querySelector("main")) out.push("no main landmark");
    if (!document.documentElement.lang) out.push("no lang on html");
    if (!document.title.trim()) out.push("empty document title");

    const ids = new Map<string, number>();
    for (const el of document.querySelectorAll("[id]")) ids.set(el.id, (ids.get(el.id) ?? 0) + 1);
    for (const [id, n] of ids) if (n > 1) out.push(`duplicate id: ${id}`);

    // WCAG 2.5.8: targets are 24 by 24 CSS px. Links inside sentences are exempt; a checkbox counts with its label.
    for (const el of document.querySelectorAll("button, [role=tab], select, summary, input, textarea, a.btn, nav a, [role=separator]")) {
      if (!visible(el) || !ours(el) || getComputedStyle(el).clipPath === "inset(50%)" || el.classList.contains("skip-link")) continue;
      let box = el.getBoundingClientRect();
      const input = el as HTMLInputElement;
      if (el.tagName === "INPUT" && (input.type === "checkbox" || input.type === "radio")) {
        const label = input.labels?.[0]?.getBoundingClientRect();
        if (label) box = new DOMRect(Math.min(box.x, label.x), Math.min(box.y, label.y), Math.max(box.right, label.right) - Math.min(box.x, label.x), Math.max(box.bottom, label.bottom) - Math.min(box.y, label.y));
      }
      const separator = el.getAttribute("role") === "separator";
      if ((!separator && box.width < 23.5) || box.height < 23.5) out.push(`target smaller than 24px (${Math.round(box.width)}x${Math.round(box.height)}): ${describe(el)}`);
    }

    // Nothing may force sideways scrolling of the page.
    if (document.documentElement.scrollWidth > window.innerWidth + 1) out.push(`page scrolls sideways: ${document.documentElement.scrollWidth} > ${window.innerWidth}`);
    return out;
  });
  expect(problems, `accessibility problems on "${screen}"`).toEqual([]);
}
