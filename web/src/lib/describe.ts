import type { NoteKind, RunEvent } from "./types";
import { num, phaseLabel, str, type AgentTask } from "./runState";
import { formatNumber } from "./format";

export interface DescribeContext {
  authorLabel: (idx: number | null) => string;
  sectionTitle: (slug: string) => string | null;
}

export type Tone = "info" | "good" | "bad" | "warn";

/** [verb phrase, whether it takes the section as its object] */
const TASKS: Record<string, [string, boolean]> = {
  position: ["writing a position memo", false],
  critique: ["critiquing the other positions", false],
  brief: ["writing the research brief", false],
  synthesise: ["combining the positions", false],
  synthesize: ["combining the positions", false],
  search: ["searching the literature", false],
  research: ["searching the literature", false],
  outline: ["outlining the paper", false],
  plan: ["planning", true],
  draft: ["drafting", true],
  review: ["reviewing", true],
  revise: ["revising", true],
  rewrite: ["rewriting", true],
  edit: ["editing", true],
  abstract: ["writing the abstract", false],
  integrate: ["integrating the sections", false],
  judge: ["comparing the versions", false],
  merge: ["merging the versions", false],
  finalise: ["finalising the paper", false],
  finalize: ["finalising the paper", false],
};

export const NOTE_KINDS: readonly (readonly [NoteKind, singular: string, plural: string])[] = [
  ["position", "Position memo", "Positions"],
  ["critique", "Critique", "Critiques"],
  ["brief", "Research brief", "Brief"],
  ["plan", "Section plan", "Plans"],
  ["review", "Review", "Reviews"],
  ["editorial", "Editorial note", "Editorial"],
  ["thinking", "Working note", "Working notes"],
];

export function noteKindLabel(kind: string): string {
  return NOTE_KINDS.find(([k]) => k === kind)?.[1] ?? kind;
}

function humanise(slug: string): string {
  const words = slug.replace(/^sec:/, "").replace(/[_-]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function target(task: AgentTask, ctx: DescribeContext): string | null {
  if (task.section === "paper") return "the whole paper";
  if (task.section === "abstract") return "the abstract";
  if (task.title) return task.title;
  if (!task.section) return null;
  return ctx.sectionTitle(task.section) ?? humanise(task.section);
}

/** "drafting Methods", "searching the literature", or a readable fallback for unknown tasks. */
export function describeTask(task: AgentTask, ctx: DescribeContext): string {
  const where = target(task, ctx);
  const known = TASKS[task.task];
  if (known) return known[1] && where ? `${known[0]} ${where}` : known[0];
  const name = task.task.replace(/[_-]+/g, " ");
  return where ? `working on ${name}: ${where}` : `working on ${name}`;
}

const taskOf = (e: RunEvent): AgentTask => ({
  task: str(e.data.task) ?? "a task",
  section: str(e.data.section),
  title: str(e.data.title),
});

const count = (n: number, one: string, many = `${one}s`) => `${formatNumber(n)} ${n === 1 ? one : many}`;

/** One feed line in plain words. */
export function describeEvent(e: RunEvent, ctx: DescribeContext): { text: string; tone: Tone } {
  const d = e.data;
  const who = ctx.authorLabel(e.author);
  switch (e.kind) {
    case "run.started": {
      const models = Array.isArray(d.models) ? d.models.length : 0;
      const what = d.kind === "iterate" ? "Iteration" : "Run";
      return { text: models ? `${what} started with ${count(models, "model")}.` : `${what} started.`, tone: "info" };
    }
    case "run.completed":
      return {
        text: `Run finished. Version ${num(d.seq)} has ${count(num(d.words), "word")} and ${count(num(d.citations), "citation")}, after ${count(num(d.versions), "version")}.`,
        tone: "good",
      };
    case "run.failed":
      return { text: `Run failed: ${str(d.error) ?? "no reason given"}`, tone: "bad" };
    case "run.cancelled":
      return { text: "Run stopped.", tone: "warn" };
    case "phase.started":
      return { text: `${str(d.label) ?? phaseLabel(str(d.phase) ?? "phase")} started.`, tone: "info" };
    case "phase.completed":
      return { text: `${phaseLabel(str(d.phase) ?? "phase")} finished.`, tone: "info" };
    case "agent.started":
      return { text: `${who} started ${describeTask(taskOf(e), ctx)}.`, tone: "info" };
    case "agent.completed": {
      const tokens = num(d.input_tokens) + num(d.output_tokens);
      const seconds = num(d.ms) / 1000;
      const cost = `${count(tokens, "token")}, ${seconds.toFixed(seconds < 10 ? 1 : 0)} s`;
      return { text: `${who} finished ${describeTask(taskOf(e), ctx)} (${cost}).`, tone: "info" };
    }
    case "agent.failed": {
      const retry = str(d.retry_with);
      return {
        text: `${who} failed ${describeTask(taskOf(e), ctx)}: ${str(d.error) ?? "no reason given"}${retry ? ` Retrying with ${retry}.` : ""}`,
        tone: "bad",
      };
    }
    case "note.added": {
      const section = str(d.section);
      const where = section ? ` on ${target({ task: "", section, title: null }, ctx)}` : "";
      const excerpt = str(d.excerpt);
      return {
        text: `${who} wrote a ${noteKindLabel(str(d.kind) ?? "note").toLowerCase()}${where}${excerpt ? `: “${excerpt}”` : "."}`,
        tone: "info",
      };
    }
    case "sources.added":
      return { text: `Found ${count(num(d.added), "source")} (${formatNumber(num(d.total))} in total).`, tone: "info" };
    case "version.committed":
      return { text: `${who} saved version ${num(d.seq)}${str(d.message) ? `: ${str(d.message)}` : "."}`, tone: "info" };
    case "compile.completed": {
      if (d.ok === true) return { text: "The PDF compiled.", tone: "good" };
      const errors = Array.isArray(d.errors) ? d.errors.length : num(d.errors);
      return { text: `The PDF did not compile${errors ? ` (${count(errors, "error")})` : ""}.`, tone: "bad" };
    }
    case "warning":
      return { text: `Warning: ${str(d.message) ?? "no details given"}`, tone: "warn" };
    default:
      return { text: String(e.kind), tone: "info" };
  }
}
