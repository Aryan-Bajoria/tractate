import { describe, expect, it } from "vitest";
import { describeEvent, describeTask, type DescribeContext } from "./describe";
import type { EventKind, RunEvent } from "./types";

const ctx: DescribeContext = {
  authorLabel: (idx) => (idx === null ? "The pipeline" : `Model ${idx}`),
  sectionTitle: (slug) => (slug === "methods" ? "Methods" : null),
};
const ev = (kind: EventKind, data: Record<string, unknown>, author: number | null = 1): RunEvent =>
  ({ id: 1, run_id: "r", ts: "2026-12-22T08:40:00.000Z", kind, author, data });
const text = (kind: EventKind, data: Record<string, unknown>, author: number | null = 1) => describeEvent(ev(kind, data, author), ctx).text;

describe("describeTask", () => {
  it("names the section a model is working on", () => {
    expect(describeTask({ task: "draft", section: "methods", title: null }, ctx)).toBe("drafting Methods");
    expect(describeTask({ task: "review", section: "results", title: "Results" }, ctx)).toBe("reviewing Results");
    expect(describeTask({ task: "revise", section: "related-work", title: null }, ctx)).toBe("revising Related work");
    expect(describeTask({ task: "revise", section: "paper", title: null }, ctx)).toBe("revising the whole paper");
  });

  it("describes tasks that have no section", () => {
    expect(describeTask({ task: "position", section: null, title: null }, ctx)).toBe("writing a position memo");
    expect(describeTask({ task: "search", section: null, title: null }, ctx)).toBe("searching the literature");
    expect(describeTask({ task: "draft", section: null, title: null }, ctx)).toBe("drafting");
  });

  it("falls back to readable words for a task it does not know", () => {
    expect(describeTask({ task: "fact_check", section: null, title: null }, ctx)).toBe("working on fact check");
    expect(describeTask({ task: "fact_check", section: "methods", title: null }, ctx)).toBe("working on fact check: Methods");
  });
});

describe("describeEvent", () => {
  it("writes feed lines in plain words", () => {
    expect(text("run.started", { kind: "write", models: ["a", "b", "c"] }, null)).toBe("Run started with 3 models.");
    expect(text("run.started", { kind: "iterate", models: ["a"] }, null)).toBe("Iteration started with 1 model.");
    expect(text("phase.started", { phase: "draft", label: "Draft" }, null)).toBe("Draft started.");
    expect(text("phase.completed", { phase: "finalize" }, null)).toBe("Finalise finished.");
    expect(text("agent.started", { task: "draft", section: "methods" })).toBe("Model 1 started drafting Methods.");
    expect(text("sources.added", { added: 5, total: 12 }, null)).toBe("Found 5 sources (12 in total).");
    expect(text("version.committed", { seq: 7, message: "Draft Methods" })).toBe("Model 1 saved version 7: Draft Methods");
    expect(text("warning", { message: "Rate limited, waiting" }, null)).toBe("Warning: Rate limited, waiting");
  });

  it("reports tokens and time for finished work", () => {
    expect(text("agent.completed", { task: "review", section: "methods", input_tokens: 1200, output_tokens: 300, ms: 4200 }))
      .toBe("Model 1 finished reviewing Methods (1,500 tokens, 4.2 s).");
  });

  it("marks failures, with the retry when there is one", () => {
    const failed = describeEvent(ev("agent.failed", { task: "draft", section: "methods", error: "Timed out.", retry_with: "Model B" }), ctx);
    expect(failed).toEqual({ text: "Model 1 failed drafting Methods: Timed out. Retrying with Model B.", tone: "bad" });
    expect(describeEvent(ev("run.failed", { error: "No key" }, null), ctx)).toEqual({ text: "Run failed: No key", tone: "bad" });
  });

  it("describes notes with their kind, section and excerpt", () => {
    expect(text("note.added", { kind: "review", section: "methods", excerpt: "Tighten the claim" }))
      .toBe("Model 1 wrote a review on Methods: “Tighten the claim”");
    expect(text("note.added", { kind: "position" })).toBe("Model 1 wrote a position memo.");
  });

  it("reads compile results whether errors is a list or a count", () => {
    expect(text("compile.completed", { ok: true, errors: [] }, null)).toBe("The PDF compiled.");
    expect(text("compile.completed", { ok: false, errors: [{ line: 1, message: "x" }, { line: 2, message: "y" }] }, null)).toBe("The PDF did not compile (2 errors).");
    expect(text("compile.completed", { ok: false, errors: 1 }, null)).toBe("The PDF did not compile (1 error).");
  });

  it("summarises a finished run", () => {
    expect(describeEvent(ev("run.completed", { seq: 14, words: 4100, citations: 1, versions: 13 }, null), ctx)).toEqual({
      text: "Run finished. Version 14 has 4,100 words and 1 citation, after 13 versions.",
      tone: "good",
    });
  });
});
