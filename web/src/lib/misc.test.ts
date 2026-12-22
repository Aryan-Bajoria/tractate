import { beforeEach, describe, expect, it } from "vitest";
import { analyticsScript, needsChoice, readChoice, storeChoice } from "./consent";
import { diffTotals, foldDiff } from "./diffView";
import { excerpt, joinList } from "./format";
import { changedDocuments } from "./labels";
import { parseBlocks, parseInline } from "./markdown";
import { isLocal, providerPlace } from "./providers";
import type { AppConfig, DiffSegment, Provider } from "./types";

describe("foldDiff", () => {
  const long = Array.from({ length: 400 }, (_, i) => `word${i}`).join(" ");

  it("leaves short diffs alone", () => {
    const segments: DiffSegment[] = [{ op: "equal", text: "a b " }, { op: "insert", text: "c " }, { op: "equal", text: "d" }];
    expect(foldDiff(segments)).toEqual(segments.map((s) => ({ kind: "segment", ...s })));
  });

  it("folds a long unchanged stretch but keeps context next to each change", () => {
    const parts = foldDiff([{ op: "delete", text: "old " }, { op: "equal", text: long }, { op: "insert", text: " new" }], 60);
    expect(parts.map((p) => p.kind)).toEqual(["segment", "segment", "gap", "segment", "segment"]);
    const gap = parts[2];
    expect(gap?.kind === "gap" && gap.words).toBeGreaterThan(300);
    expect(parts.map((p) => p.text).join("")).toBe(`old ${long} new`);
  });

  it("needs no leading context at the start of the text or trailing context at the end", () => {
    expect(foldDiff([{ op: "equal", text: long }, { op: "insert", text: "x" }], 60).map((p) => p.kind)).toEqual(["gap", "segment", "segment"]);
    expect(foldDiff([{ op: "insert", text: "x" }, { op: "equal", text: long }], 60).map((p) => p.kind)).toEqual(["segment", "segment", "gap"]);
  });

  it("counts added and removed words", () => {
    expect(diffTotals([{ op: "insert", text: "two words " }, { op: "equal", text: "same" }, { op: "delete", text: " one" }]))
      .toEqual({ inserted: 2, deleted: 1 });
  });
});

describe("markdown subset", () => {
  it("parses headings, paragraphs and lists", () => {
    expect(parseBlocks("# Title\n\nFirst line\nsecond line\n\n- a\n- b\n\n1. one\n2. two\n\n> quoted")).toEqual([
      { kind: "heading", level: 1, text: "Title" },
      { kind: "paragraph", text: "First line second line" },
      { kind: "list", ordered: false, items: ["a", "b"] },
      { kind: "list", ordered: true, items: ["one", "two"] },
      { kind: "quote", text: "quoted" },
    ]);
  });

  it("keeps code blocks verbatim and survives an unclosed fence", () => {
    expect(parseBlocks("```\n\\cite{a}\n```")).toEqual([{ kind: "code", text: "\\cite{a}" }]);
    expect(parseBlocks("```\nno end")).toEqual([{ kind: "code", text: "no end" }]);
  });

  it("parses inline emphasis and code, and leaves stray asterisks as text", () => {
    expect(parseInline("a **b** *c* `d` e")).toEqual([
      { kind: "text", text: "a " }, { kind: "strong", text: "b" }, { kind: "text", text: " " },
      { kind: "em", text: "c" }, { kind: "text", text: " " }, { kind: "code", text: "d" }, { kind: "text", text: " e" },
    ]);
    expect(parseInline("2 * 3 = 6")).toEqual([{ kind: "text", text: "2 * 3 = 6" }]);
  });
});

describe("cookie choice", () => {
  const config = (analytics: boolean) => ({ analytics: analytics ? { script_url: "/a.js" } : null }) as AppConfig;
  beforeEach(() => localStorage.clear());

  it("asks on a first visit and remembers the answer with a timestamp", () => {
    expect(readChoice()).toBeNull();
    expect(needsChoice(config(false), readChoice())).toBe(true);
    const stored = storeChoice("acknowledged");
    expect(readChoice()).toEqual(stored);
    expect(Number.isNaN(Date.parse(stored.at))).toBe(false);
    expect(needsChoice(config(false), readChoice())).toBe(false);
  });

  it("asks again when analytics is configured after a plain acknowledgement", () => {
    storeChoice("acknowledged");
    expect(needsChoice(config(true), readChoice())).toBe(true);
    storeChoice("essential");
    expect(needsChoice(config(true), readChoice())).toBe(false);
  });

  it("ignores an analytics script on another origin, so no third-party request is ever made", () => {
    const elsewhere = { analytics: { script_url: "https://stats.example.net/a.js" } } as AppConfig;
    expect(analyticsScript(elsewhere)).toBeNull();
    expect(analyticsScript({ analytics: { script_url: "//stats.example.net/a.js" } } as AppConfig)).toBeNull();
    expect(analyticsScript(config(true))).toBe("/a.js");
    expect(analyticsScript(config(false))).toBeNull();
    storeChoice("acknowledged");
    expect(needsChoice(elsewhere, readChoice())).toBe(false);
  });

  it("ignores a corrupted stored value", () => {
    localStorage.setItem("cookie-choice", "{not json");
    expect(readChoice()).toBeNull();
    localStorage.setItem("cookie-choice", JSON.stringify({ choice: "everything", at: "x" }));
    expect(readChoice()).toBeNull();
  });
});

describe("small helpers", () => {
  it("shortens text at a word boundary", () => {
    expect(excerpt("short", 20)).toBe("short");
    expect(excerpt("one two three four five", 12)).toBe("one two…");
    expect(excerpt("  spaced \n out  ", 20)).toBe("spaced out");
  });

  it("joins a list in words", () => {
    expect(joinList([])).toBe("");
    expect(joinList(["OpenAlex"])).toBe("OpenAlex");
    expect(joinList(["OpenAlex", "Crossref"])).toBe("OpenAlex and Crossref");
    expect(joinList(["OpenAlex", "Crossref", "arXiv"])).toBe("OpenAlex, Crossref and arXiv");
  });

  it("names the changed legal documents in a fixed order, with the page each one is on", () => {
    expect(changedDocuments([])).toEqual([]);
    expect(changedDocuments(["privacy"])).toEqual([{ slug: "privacy", title: "Privacy Policy" }]);
    expect(changedDocuments(["privacy", "terms"]).map((d) => d.title)).toEqual(["Terms of Service", "Privacy Policy"]);
  });

  it("recognises local providers from the base URL", () => {
    const p = (base_url: string, kind: Provider["kind"] = "openai") => ({ base_url, kind }) as Provider;
    expect(isLocal(p("http://localhost:11434/v1"))).toBe(true);
    expect(isLocal(p("http://127.0.0.1:8000"))).toBe(true);
    expect(isLocal(p("http://192.168.1.20:1234/v1"))).toBe(true);
    expect(isLocal(p("http://gpu-box.local/v1"))).toBe(true);
    expect(isLocal(p("https://api.example.com/v1"))).toBe(false);
    expect(isLocal(p("not a url"))).toBe(false);
    expect(providerPlace(p("", "demo"))).toBe("Built in, offline");
    expect(providerPlace(p("https://api.example.com"))).toBe("Cloud API");
  });
});
