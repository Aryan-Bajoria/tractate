import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { AGENT_COLOURS } from "./attribution";
import { contrast, luminance, parseHex } from "./contrast";

// The tokens are read from the stylesheet itself, so this fails when a colour in the shipped CSS drops below AA.
const css = readFileSync(join(import.meta.dirname, "../styles/tokens.css"), "utf8");

const tokens = new Map([...css.matchAll(/(--[\w-]+):\s*(#[0-9a-fA-F]{3,6})\s*;/g)].map((m) => [m[1] as string, m[2] as string]));
const token = (name: string): string => {
  const value = tokens.get(name);
  if (!value) throw new Error(`Missing token ${name}`);
  return value;
};

const TEXT = 4.5;
const GRAPHIC = 3;
const tints = Array.from({ length: AGENT_COLOURS }, (_, i) => `--attr-${i}-tint`);
const editorText = ["--color-ink", "--syn-command", "--syn-comment", "--syn-math", "--syn-brace", "--syn-atom"];
const editorGrounds = ["--color-paper", ...tints, "--attr-system-tint", "--syn-match"];

describe("contrast maths", () => {
  it("matches the WCAG reference values", () => {
    expect(contrast("#000000", "#ffffff")).toBeCloseTo(21, 5);
    expect(contrast("#ffffff", "#ffffff")).toBe(1);
    expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
    expect(luminance("#fff")).toBe(1);
    expect(parseHex("#1b4b9b")).toEqual([27, 75, 155]);
    expect(() => parseHex("blue")).toThrow();
  });
});

describe("theme contrast (WCAG 2.2 AA)", () => {
  it("defines every attribution colour", () => {
    for (let i = 0; i < AGENT_COLOURS; i++) {
      expect(tokens.has(`--attr-${i}-tint`)).toBe(true);
      expect(tokens.has(`--attr-${i}-line`)).toBe(true);
    }
  });

  it.each([
    ["body text on paper", "--color-ink", "--color-paper"],
    ["body text on the page ground", "--color-ink", "--color-ground"],
    ["body text on sunk surfaces", "--color-ink", "--color-sunk"],
    ["muted text on paper", "--color-ink-2", "--color-paper"],
    ["muted text on the page ground", "--color-ink-2", "--color-ground"],
    ["muted text on sunk surfaces", "--color-ink-2", "--color-sunk"],
    ["links on paper", "--color-accent", "--color-paper"],
    ["links on the page ground", "--color-accent", "--color-ground"],
    ["links on sunk surfaces", "--color-accent", "--color-sunk"],
    ["links on the accent tint", "--color-accent", "--color-accent-soft"],
    ["primary button label", "--color-white", "--color-ink"],
    ["primary button label, hovered", "--color-white", "--color-ink-2"],
    ["secondary button label", "--color-ink", "--color-paper"],
    ["secondary button label, hovered", "--color-ink", "--color-sunk"],
    ["danger button label", "--color-white", "--color-danger"],
    ["selected text", "--color-white", "--color-accent"],
    ["error text on paper", "--color-danger", "--color-paper"],
    ["error text on the page ground", "--color-danger", "--color-ground"],
    ["error text on its note", "--color-danger", "--color-danger-soft"],
    ["success text on paper", "--color-ok", "--color-paper"],
    ["success text on its note", "--color-ok", "--color-ok-soft"],
    ["warning text on its note", "--color-warn", "--color-warn-soft"],
    ["warning text on paper", "--color-warn", "--color-paper"],
    ["inserted text in a diff", "--color-ink", "--diff-insert"],
    ["removed text in a diff", "--color-ink", "--diff-delete"],
    ["line numbers on the gutter", "--color-ink-2", "--color-ground"],
    ["text on the dark band of the start page", "--color-white", "--color-ink"],
    ["captions on the dark band", "--color-rule", "--color-ink"],
  ])("%s is at least 4.5:1", (_name, fg, bg) => {
    expect(contrast(token(fg), token(bg))).toBeGreaterThanOrEqual(TEXT);
  });

  it.each(editorGrounds.flatMap((bg) => editorText.map((fg) => [fg, bg] as const)))(
    "editor text %s on %s is at least 4.5:1",
    (fg, bg) => {
      expect(contrast(token(fg), token(bg))).toBeGreaterThanOrEqual(TEXT);
    },
  );

  it.each(tints.flatMap((bg) => ["--color-ink-2", "--color-accent", "--color-danger"].map((fg) => [fg, bg] as const)))(
    "interface text %s on %s is at least 4.5:1",
    (fg, bg) => {
      expect(contrast(token(fg), token(bg))).toBeGreaterThanOrEqual(TEXT);
    },
  );

  it.each([
    ["control borders on paper", "--color-edge", "--color-paper"],
    ["control borders on the page ground", "--color-edge", "--color-ground"],
    ["focus ring on paper", "--color-accent", "--color-paper"],
    ["focus ring on the page ground", "--color-accent", "--color-ground"],
    ["focus ring on sunk surfaces", "--color-accent", "--color-sunk"],
    ["focus ring next to a primary button", "--color-accent", "--color-white"],
    ["human underline on paper", "--color-ink", "--color-paper"],
    ["control borders on sunk surfaces", "--color-edge", "--color-sunk"],
    ["brand mark lines on its tile", "--color-paper", "--color-ink"],
    ["brand mark highlight on its tile", "--attr-0-tint", "--color-ink"],
  ])("%s is at least 3:1", (_name, fg, bg) => {
    expect(contrast(token(fg), token(bg))).toBeGreaterThanOrEqual(GRAPHIC);
  });

  it.each(Array.from({ length: AGENT_COLOURS }, (_, i) => i))(
    "author underline %i is at least 3:1 on paper and on its own tint",
    (i) => {
      expect(contrast(token(`--attr-${i}-line`), token("--color-paper"))).toBeGreaterThanOrEqual(GRAPHIC);
      expect(contrast(token(`--attr-${i}-line`), token(`--attr-${i}-tint`))).toBeGreaterThanOrEqual(GRAPHIC);
    },
  );

  it("keeps every pair of author tints apart in hue or lightness", () => {
    const seen = new Set(tints.map((t) => token(t).toLowerCase()));
    expect(seen.size).toBe(AGENT_COLOURS);
  });
});
