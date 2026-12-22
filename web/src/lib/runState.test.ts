import { describe, expect, it } from "vitest";
import { FEED_LIMIT, initialRunState, reduce, reduceAll, type RunState } from "./runState";
import type { EventKind, RunEvent } from "./types";

let nextId = 1;
const ev = (kind: EventKind, data: Record<string, unknown> = {}, author: number | null = null, run = "run_1"): RunEvent =>
  ({ id: nextId++, run_id: run, ts: "2026-12-22T08:40:00.000Z", kind, author, data });
const play = (events: RunEvent[], from: RunState = initialRunState) => reduceAll(from, events);
const stepStates = (s: RunState) => Object.fromEntries(s.steps.map((x) => [x.phase, x.state]));

describe("run event reducer", () => {
  it("starts a write run with the whole pipeline pending", () => {
    const s = play([ev("run.started", { kind: "write", models: ["a", "b"] })]);
    expect(s.status).toBe("running");
    expect(s.kind).toBe("write");
    expect(s.steps.map((x) => x.phase)).toEqual(["deliberate", "research", "outline", "draft", "review", "integrate", "finalise"]);
    expect(s.steps.every((x) => x.state === "pending")).toBe(true);
    expect(s.announcement).toBe("Run started.");
  });

  it("marks the current phase and finishes earlier ones", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("phase.started", { phase: "deliberate", label: "Deliberate" }),
      ev("phase.completed", { phase: "deliberate" }),
      ev("phase.started", { phase: "research", label: "Research" }),
    ]);
    expect(stepStates(s)).toMatchObject({ deliberate: "done", research: "active", outline: "pending" });
    expect(s.announcement).toBe("Research phase started.");
  });

  it("closes a phase that never sent phase.completed when the next one starts", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("phase.started", { phase: "deliberate" }),
      ev("phase.started", { phase: "research" }),
    ]);
    expect(stepStates(s)).toMatchObject({ deliberate: "done", research: "active" });
  });

  it("shows phases the run jumped over as skipped", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("phase.started", { phase: "deliberate" }),
      ev("phase.started", { phase: "outline" }),
      ev("phase.started", { phase: "draft" }),
      ev("phase.started", { phase: "integrate" }),
    ]);
    expect(stepStates(s)).toMatchObject({ research: "skipped", review: "skipped", integrate: "active", finalise: "pending" });
  });

  it("accepts the American spelling of the last phase and unknown phases", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("phase.started", { phase: "deliberate" }),
      ev("phase.started", { phase: "fact_check", label: "Fact check" }),
      ev("phase.started", { phase: "finalize" }),
    ]);
    expect(s.steps.map((x) => x.phase)).toContain("fact_check");
    expect(s.steps.findIndex((x) => x.phase === "fact_check")).toBe(1);
    expect(stepStates(s)).toMatchObject({ fact_check: "done", finalise: "active" });
    expect(s.steps.some((x) => x.phase === "finalize")).toBe(false);
  });

  it("builds the steps of an iterate run from the phases it sends", () => {
    const s = play([
      ev("run.started", { kind: "iterate" }),
      ev("phase.started", { phase: "revise", label: "Revise" }),
    ]);
    expect(s.kind).toBe("iterate");
    expect(s.steps).toEqual([{ phase: "revise", label: "Revise", state: "active" }]);
  });

  it("tracks what each agent is doing, including two tasks at once", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("agent.started", { task: "draft", section: "methods", title: "Methods" }, 2),
      ev("agent.started", { task: "draft", section: "results" }, 2),
      ev("agent.started", { task: "review", section: "methods" }, 3),
      ev("agent.completed", { task: "draft", section: "methods", input_tokens: 100, output_tokens: 40, ms: 900 }, 2),
    ]);
    expect(s.agents[2]?.tasks).toEqual([{ task: "draft", section: "results", title: null }]);
    expect(s.agents[3]?.tasks).toHaveLength(1);
    expect(s.agents[2]?.usage).toEqual({ input_tokens: 100, output_tokens: 40 });
    expect(s.usage).toEqual({ input_tokens: 100, output_tokens: 40 });
  });

  it("adds up token usage across agents", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("agent.started", { task: "position" }, 1),
      ev("agent.started", { task: "position" }, 2),
      ev("agent.completed", { task: "position", input_tokens: 10, output_tokens: 5 }, 1),
      ev("agent.completed", { task: "position", input_tokens: 20, output_tokens: 7 }, 2),
      ev("agent.started", { task: "brief" }, 1),
      ev("agent.completed", { task: "brief", input_tokens: 1, output_tokens: 1 }, 1),
    ]);
    expect(s.usage).toEqual({ input_tokens: 31, output_tokens: 13 });
    expect(s.agents[1]?.usage).toEqual({ input_tokens: 11, output_tokens: 6 });
    expect(s.agents[1]?.tasks).toEqual([]);
  });

  it("records an agent failure without counting tokens", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("agent.started", { task: "draft", section: "intro" }, 1),
      ev("agent.failed", { task: "draft", section: "intro", error: "timeout", retry_with: "Other" }, 1),
    ]);
    expect(s.agents[1]).toMatchObject({ tasks: [], lastError: "timeout", usage: { input_tokens: 0, output_tokens: 0 } });
  });

  it("finishes a run: result, steps closed, agents idle", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("phase.started", { phase: "deliberate" }),
      ev("phase.started", { phase: "finalise" }),
      ev("agent.started", { task: "finalise" }, 1),
      ev("run.completed", { seq: 14, words: 4100, citations: 22, versions: 13 }),
    ]);
    expect(s.status).toBe("succeeded");
    expect(s.result).toEqual({ seq: 14, words: 4100, citations: 22, versions: 13 });
    expect(stepStates(s)).toMatchObject({ deliberate: "done", research: "skipped", finalise: "done" });
    expect(s.agents[1]?.tasks).toEqual([]);
    expect(s.announcement).toBe("Run finished. Version 14 is ready.");
  });

  it("keeps the error text of a failed run and marks the phase it failed in", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("phase.started", { phase: "draft" }),
      ev("run.failed", { error: "Provider returned 401" }),
    ]);
    expect(s.status).toBe("failed");
    expect(s.error).toBe("Provider returned 401");
    expect(stepStates(s)).toMatchObject({ draft: "failed", review: "pending" });
    expect(s.announcement).toBe("Run failed: Provider returned 401");
  });

  it("handles a failure with no reason and a cancellation", () => {
    expect(play([ev("run.started"), ev("run.failed")]).error).toMatch(/without giving a reason/);
    const s = play([ev("run.started", { kind: "write" }), ev("phase.started", { phase: "draft" }), ev("run.cancelled")]);
    expect(s.status).toBe("cancelled");
    expect(stepStates(s).draft).toBe("stopped");
  });

  it("ignores events it has already applied", () => {
    const events = [ev("run.started", { kind: "write" }), ev("agent.started", { task: "position" }, 1), ev("agent.completed", { task: "position", input_tokens: 5, output_tokens: 5 }, 1)];
    const once = play(events);
    const twice = play(events, once);
    expect(twice).toBe(once);
    expect(reduce(once, events[2] as RunEvent)).toBe(once);
    expect(once.feed).toHaveLength(3);
    expect(once.lastId).toBe(events[2]?.id);
  });

  it("resets the stepper, roster and usage when a new run starts, and keeps the feed", () => {
    const s = play([
      ev("run.started", { kind: "write" }),
      ev("agent.started", { task: "position" }, 1),
      ev("agent.completed", { task: "position", input_tokens: 5, output_tokens: 5 }, 1),
      ev("run.failed", { error: "x" }),
      ev("run.started", { kind: "iterate" }, null, "run_2"),
    ]);
    expect(s.runId).toBe("run_2");
    expect(s.status).toBe("running");
    expect(s.error).toBeNull();
    expect(s.agents).toEqual({});
    expect(s.usage).toEqual({ input_tokens: 0, output_tokens: 0 });
    expect(s.feed).toHaveLength(5);
  });

  it("copes with joining a run after it started", () => {
    const s = play([ev("phase.started", { phase: "review", label: "Review" }, null, "run_9"), ev("agent.started", { task: "review" }, 4, "run_9")]);
    expect(s.runId).toBe("run_9");
    expect(s.status).toBe("running");
    expect(s.steps).toEqual([{ phase: "review", label: "Review", state: "active" }]);
    expect(s.agents[4]?.tasks).toHaveLength(1);
  });

  it("does not throw on events with missing or wrong data", () => {
    const odd = [
      ev("run.started", { kind: 7 }),
      ev("phase.started", {}),
      ev("phase.completed", {}),
      ev("agent.started", {}, 1),
      ev("agent.started", { task: "draft" }, null),
      ev("agent.completed", { task: "draft", input_tokens: "many" }, 1),
      ev("note.added", {}),
      ev("sources.added", { added: "x" }),
      ev("version.committed", {}),
      ev("compile.completed", {}),
      ev("warning", {}),
      ev("something.new" as EventKind, {}),
    ];
    expect(() => play(odd)).not.toThrow();
    expect(play(odd).usage).toEqual({ input_tokens: 0, output_tokens: 0 });
  });

  it("caps the feed", () => {
    const many = [ev("run.started"), ...Array.from({ length: FEED_LIMIT + 50 }, () => ev("warning", { message: "w" }))];
    const s = play(many);
    expect(s.feed).toHaveLength(FEED_LIMIT);
    expect(s.feed.at(-1)?.id).toBe(many.at(-1)?.id);
  });

  it("changes the announcement only on phase and run events", () => {
    const start = play([ev("run.started", { kind: "write" }), ev("phase.started", { phase: "draft" })]);
    const later = play([ev("agent.started", { task: "draft" }, 1), ev("note.added", { kind: "plan" }, 1), ev("version.committed", { seq: 3 }, 1)], start);
    expect(later.announcement).toBe(start.announcement);
  });
});
