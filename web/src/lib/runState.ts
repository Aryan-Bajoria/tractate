import type { Id, RunEvent, TokenUsage } from "./types";

export type StepState = "pending" | "active" | "done" | "skipped" | "failed" | "stopped";

export interface Step {
  phase: string;
  label: string;
  state: StepState;
}

export interface AgentTask {
  task: string;
  section: string | null;
  title: string | null;
}

export interface AgentActivity {
  author: number;
  tasks: AgentTask[];
  lastError: string | null;
  usage: TokenUsage;
}

export interface RunResult {
  seq: number;
  words: number;
  citations: number;
  versions: number;
}

export interface RunState {
  /** Highest event id applied. Used to resume the stream and to drop duplicates. */
  lastId: number;
  runId: Id | null;
  kind: "write" | "iterate" | null;
  status: "none" | "running" | "succeeded" | "failed" | "cancelled";
  steps: Step[];
  agents: Record<number, AgentActivity>;
  usage: TokenUsage;
  /** Every event seen, oldest first, capped at FEED_LIMIT. */
  feed: RunEvent[];
  error: string | null;
  result: RunResult | null;
  /** One short sentence for the live region. Changes only on phase and run events. */
  announcement: string;
}

export const FEED_LIMIT = 500;

/** The full-paper pipeline, in order. Phase ids the server sends that are not here are shown as they arrive. */
export const WRITE_PHASES: readonly (readonly [phase: string, label: string])[] = [
  ["deliberate", "Deliberate"],
  ["research", "Research"],
  ["outline", "Outline"],
  ["draft", "Draft"],
  ["review", "Review"],
  ["integrate", "Integrate"],
  ["finalise", "Finalise"],
];

const PHASE_ALIASES: Record<string, string> = { finalize: "finalise" };

export const initialRunState: RunState = {
  lastId: 0,
  runId: null,
  kind: null,
  status: "none",
  steps: [],
  agents: {},
  usage: { input_tokens: 0, output_tokens: 0 },
  feed: [],
  error: null,
  result: null,
  announcement: "",
};

export const str = (v: unknown): string | null => (typeof v === "string" && v !== "" ? v : null);
export const num = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) ? v : 0);

const canonical = (phase: string) => PHASE_ALIASES[phase] ?? phase;

export function phaseLabel(phase: string): string {
  const id = canonical(phase);
  const known = WRITE_PHASES.find(([p]) => p === id);
  return known ? known[1] : id.charAt(0).toUpperCase() + id.slice(1).replace(/[_-]/g, " ");
}

function beginRun(state: RunState, runId: Id, kind: RunState["kind"]): RunState {
  return {
    ...state,
    runId,
    kind,
    status: "running",
    steps: kind === "write" ? WRITE_PHASES.map(([phase, label]) => ({ phase, label, state: "pending" })) : [],
    agents: {},
    usage: { input_tokens: 0, output_tokens: 0 },
    error: null,
    result: null,
  };
}

function startPhase(steps: Step[], phase: string, label: string | null): Step[] {
  const id = canonical(phase);
  const next = steps.map((s): Step => (s.state === "active" ? { ...s, state: "done" } : s));
  let at = next.findIndex((s) => s.phase === id);
  if (at === -1) {
    const lastBegun = next.findLastIndex((s) => s.state !== "pending");
    at = lastBegun + 1;
    next.splice(at, 0, { phase: id, label: label ?? phaseLabel(id), state: "active" });
  } else {
    next[at] = { phase: id, label: label ?? (next[at] as Step).label, state: "active" };
  }
  return next.map((s, i): Step => (i < at && s.state === "pending" ? { ...s, state: "skipped" } : s));
}

function endSteps(steps: Step[], active: StepState, pending: StepState): Step[] {
  return steps.map((s): Step => {
    if (s.state === "active") return { ...s, state: active };
    if (s.state === "pending") return { ...s, state: pending };
    return s;
  });
}

function agentOf(state: RunState, author: number): AgentActivity {
  return state.agents[author]
    ?? { author, tasks: [], lastError: null, usage: { input_tokens: 0, output_tokens: 0 } };
}

function withoutTask(tasks: AgentTask[], task: string, section: string | null): AgentTask[] {
  const at = tasks.findIndex((t) => t.task === task && t.section === section);
  return at === -1 ? tasks : tasks.filter((_, i) => i !== at);
}

const idleAgents = (agents: RunState["agents"]): RunState["agents"] =>
  Object.fromEntries(Object.entries(agents).map(([k, a]) => [k, { ...a, tasks: [] }]));

/** Applies one event. Pure; events at or below `lastId` are ignored so replays are harmless. */
export function reduce(prev: RunState, event: RunEvent): RunState {
  if (event.id <= prev.lastId) return prev;
  const d = event.data;
  let state: RunState = { ...prev, lastId: event.id, feed: [...prev.feed, event].slice(-FEED_LIMIT) };
  if (event.kind === "run.started") {
    const kind = d.kind === "iterate" ? "iterate" : "write";
    return {
      ...beginRun(state, event.run_id, kind),
      announcement: kind === "write" ? "Run started." : "Iteration started.",
    };
  }
  // The stream was joined part-way through a run whose start we never saw.
  if (state.runId !== event.run_id) state = beginRun(state, event.run_id, null);

  switch (event.kind) {
    case "run.completed":
      return {
        ...state,
        status: "succeeded",
        steps: endSteps(state.steps, "done", "skipped"),
        agents: idleAgents(state.agents),
        result: { seq: num(d.seq), words: num(d.words), citations: num(d.citations), versions: num(d.versions) },
        announcement: `Run finished. Version ${num(d.seq)} is ready.`,
      };
    case "run.failed": {
      const error = str(d.error) ?? "The run failed without giving a reason.";
      return {
        ...state,
        status: "failed",
        error,
        steps: endSteps(state.steps, "failed", "pending"),
        agents: idleAgents(state.agents),
        announcement: `Run failed: ${error}`,
      };
    }
    case "run.cancelled":
      return {
        ...state,
        status: "cancelled",
        steps: endSteps(state.steps, "stopped", "pending"),
        agents: idleAgents(state.agents),
        announcement: "Run stopped.",
      };
    case "phase.started": {
      const phase = str(d.phase);
      if (!phase) return state;
      const steps = startPhase(state.steps, phase, str(d.label));
      const label = steps.find((s) => s.state === "active")?.label ?? phaseLabel(phase);
      return { ...state, steps, announcement: `${label} phase started.` };
    }
    case "phase.completed": {
      const id = canonical(str(d.phase) ?? "");
      return {
        ...state,
        steps: state.steps.map((s): Step => (s.phase === id ? { ...s, state: "done" } : s)),
      };
    }
    case "agent.started": {
      const task = str(d.task);
      if (event.author === null || !task) return state;
      const agent = agentOf(state, event.author);
      const entry = { task, section: str(d.section), title: str(d.title) };
      return {
        ...state,
        agents: { ...state.agents, [event.author]: { ...agent, tasks: [...agent.tasks, entry], lastError: null } },
      };
    }
    case "agent.completed":
    case "agent.failed": {
      if (event.author === null) return state;
      const agent = agentOf(state, event.author);
      const failed = event.kind === "agent.failed";
      const used = failed
        ? { input_tokens: 0, output_tokens: 0 }
        : { input_tokens: num(d.input_tokens), output_tokens: num(d.output_tokens) };
      const add = (a: TokenUsage): TokenUsage => ({
        input_tokens: a.input_tokens + used.input_tokens,
        output_tokens: a.output_tokens + used.output_tokens,
      });
      return {
        ...state,
        usage: add(state.usage),
        agents: {
          ...state.agents,
          [event.author]: {
            ...agent,
            tasks: withoutTask(agent.tasks, str(d.task) ?? "", str(d.section)),
            lastError: failed ? str(d.error) ?? "Failed" : null,
            usage: add(agent.usage),
          },
        },
      };
    }
    default:
      return state;
  }
}

export const reduceAll = (state: RunState, events: readonly RunEvent[]): RunState =>
  events.reduce(reduce, state);
