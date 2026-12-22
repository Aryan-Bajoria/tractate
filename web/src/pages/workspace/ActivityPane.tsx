import { Check, Minus, X } from "lucide-react";
import type { AuthorStyle } from "../../lib/attribution";
import { describeEvent, describeTask, type DescribeContext } from "../../lib/describe";
import { formatNumber, formatTime } from "../../lib/format";
import type { RunState, Step } from "../../lib/runState";
import { AuthorBadge } from "./AuthorBadge";

interface Props {
  run: RunState;
  authors: Map<number, AuthorStyle>;
  ctx: DescribeContext;
  /** The server says a run is queued or running. */
  active: boolean;
  onStop: () => void;
  onStartAgain: () => void;
}

const STEP_NOTE: Record<Step["state"], string> = {
  pending: "not started",
  active: "in progress",
  done: "done",
  skipped: "skipped",
  failed: "failed",
  stopped: "stopped",
};

function Stepper({ steps }: { steps: Step[] }) {
  return (
    <ol aria-label="Pipeline" className="flex flex-wrap gap-x-1 gap-y-2">
      {steps.map((s, i) => {
        const current = s.state === "active";
        return (
          <li key={s.phase} aria-current={current ? "step" : undefined} className="flex items-center gap-1.5 pr-2 text-[0.9375rem]">
            <span
              aria-hidden="true"
              className={`flex size-6 shrink-0 items-center justify-center rounded-full border text-xs font-[650] ${
                current ? "border-ink bg-ink text-white"
                  : s.state === "done" ? "border-ink text-ink"
                  : s.state === "failed" || s.state === "stopped" ? "border-danger text-danger"
                  : "border-edge text-ink-2"
              }`}
            >
              {s.state === "done" ? <Check size={14} /> : s.state === "failed" || s.state === "stopped" ? <X size={14} /> : s.state === "skipped" ? <Minus size={14} /> : i + 1}
            </span>
            <span className={current ? "font-[650] underline decoration-2 underline-offset-[0.3em]" : s.state === "pending" || s.state === "skipped" ? "text-ink-2" : ""}>
              {s.label}
            </span>
            <span className="sr-only">({STEP_NOTE[s.state]})</span>
          </li>
        );
      })}
    </ol>
  );
}

const tokens = (u: RunState["usage"]) => `${formatNumber(u.input_tokens)} / ${formatNumber(u.output_tokens)}`;

const STATUS_LINE: Record<RunState["status"], string> = {
  none: "No run yet",
  running: "Run in progress",
  succeeded: "Run finished",
  failed: "Run failed",
  cancelled: "Run stopped",
};

export function ActivityPane({ run, authors, ctx, active, onStop, onStartAgain }: Props) {
  const agents = Object.values(run.agents).sort((a, b) => a.author - b.author);
  const working = run.status === "running";
  const feed = [...run.feed].reverse();
  return (
    <div className="grid grid-cols-[minmax(0,1fr)] gap-6 p-4 sm:p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h3 className="text-lg">{active && !working ? "Run queued" : STATUS_LINE[run.status]}</h3>
        {active && <button type="button" className="btn btn-sm" onClick={onStop}>Stop run</button>}
      </div>

      {run.status === "none" && !active && (
        <p className="text-ink-2">When a run starts, this tab shows each phase, what every model is doing and what it wrote.</p>
      )}
      {run.status === "failed" && (
        <div className="grid gap-3">
          <p role="alert" className="note note-bad">{run.error}</p>
          <div><button type="button" className="btn" onClick={onStartAgain}>Start again</button></div>
        </div>
      )}
      {run.status === "cancelled" && (
        <div className="grid gap-3">
          <p className="note">The run was stopped. Versions saved before that are kept.</p>
          <div><button type="button" className="btn" onClick={onStartAgain}>Start again</button></div>
        </div>
      )}
      {run.status === "succeeded" && run.result && (
        <p className="note note-good">
          Version {run.result.seq} is ready: {formatNumber(run.result.words)} words and {formatNumber(run.result.citations)} citations.
        </p>
      )}

      {run.steps.length > 0 && <Stepper steps={run.steps} />}

      {agents.length > 0 && (
        <section aria-labelledby="roster-heading">
          <h4 id="roster-heading" className="mb-2 text-[0.9375rem]">Models</h4>
          <div className="@container">
            <table className="w-full table-fixed border-collapse text-[0.9375rem]">
              <thead>
                <tr className="border-b border-rule text-left text-sm text-ink-2">
                  <th scope="col" className="w-[44%] py-1.5 pr-3 font-[480] @md:w-[38%]">Model</th>
                  <th scope="col" className="py-1.5 pr-3 font-[480]">Doing now</th>
                  <th scope="col" className="hidden w-36 py-1.5 text-right font-[480] @md:table-cell">Tokens in / out</th>
                </tr>
              </thead>
              <tbody>
                {agents.map((a) => (
                  <tr key={a.author} className="border-b border-rule align-top">
                    <th scope="row" className="py-2 pr-3 text-left font-[420]"><AuthorBadge style={authors.get(a.author)} fallback={`Author ${a.author}`} /></th>
                    <td className="py-2 pr-3">
                      {a.tasks.length > 0
                        ? a.tasks.map((t) => describeTask(t, ctx)).join(", ")
                        : a.lastError && working ? <span className="text-danger">failed: {a.lastError}</span>
                        : <span className="text-ink-2">idle</span>}
                      <span className="block text-sm text-ink-2 @md:hidden">
                        {formatNumber(a.usage.input_tokens)} tokens in, {formatNumber(a.usage.output_tokens)} out
                      </span>
                    </td>
                    <td className="hidden py-2 text-right font-mono text-[0.8125rem] whitespace-nowrap @md:table-cell">{tokens(a.usage)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="flex flex-wrap justify-between gap-x-3 py-2 text-[0.9375rem] font-[560]">
              Total tokens in / out for this run
              <span className="font-mono text-[0.8125rem]" data-testid="run-tokens">{tokens(run.usage)}</span>
            </p>
          </div>
        </section>
      )}

      {feed.length > 0 && (
        <section aria-labelledby="feed-heading">
          <h4 id="feed-heading" className="mb-2 text-[0.9375rem]">
            What happened <span className="font-[420] text-ink-2">· newest first</span>
          </h4>
          <ol className="grid gap-1.5 text-[0.9375rem]">
            {feed.map((e) => {
              const { text, tone } = describeEvent(e, ctx);
              return (
                <li key={e.id} className="grid grid-cols-[4.25rem_1fr] gap-x-2">
                  <time dateTime={e.ts} className="pt-0.5 font-mono text-[0.75rem] text-ink-2">{formatTime(e.ts)}</time>
                  <span className={`[overflow-wrap:anywhere] ${tone === "bad" ? "font-[560] text-danger" : tone === "good" ? "font-[560] text-ok" : tone === "warn" ? "text-warn" : ""}`}>
                    {text}
                  </span>
                </li>
              );
            })}
          </ol>
        </section>
      )}
    </div>
  );
}
