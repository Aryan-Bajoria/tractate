import { useEffect, useReducer, useRef } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { urls } from "../../lib/api";
import { keys } from "../../lib/queries";
import { initialRunState, num, reduceAll, type RunState } from "../../lib/runState";
import type { EventKind, Id, PaperDetail, RunEvent } from "../../lib/types";

const BATCH_MS = 60;
const RETRY_MS = [1000, 2000, 5000, 10000];

function isRunEvent(v: unknown): v is RunEvent {
  if (typeof v !== "object" || v === null) return false;
  const e = v as Record<string, unknown>;
  return typeof e.id === "number" && typeof e.kind === "string" && typeof e.run_id === "string"
    && typeof e.data === "object" && e.data !== null;
}

const RUN_BOUNDARY: readonly EventKind[] = ["run.started", "run.completed", "run.failed", "run.cancelled"];

/**
 * Follows a paper's event stream. Events are applied in small batches through the
 * pure reducer, and the queries they make stale are refetched, so the editor,
 * notes, sources and history update as the models work.
 */
export function useRunEvents(paperId: Id): RunState {
  const client = useQueryClient();
  const [state, apply] = useReducer(reduceAll, initialRunState);
  const lastId = useRef(0);

  useEffect(() => {
    let source: EventSource | null = null;
    let queue: RunEvent[] = [];
    let batchTimer = 0;
    let retryTimer = 0;
    let failures = 0;
    let stopped = false;

    const refresh = (batch: RunEvent[]) => {
      const stale = new Set<readonly unknown[]>();
      const head = client.getQueryData<PaperDetail>(keys.paper(paperId))?.head.seq ?? 0;
      for (const e of batch) {
        if (e.kind === "version.committed" && num(e.data.seq) > head) {
          stale.add(keys.paper(paperId)).add(keys.versions(paperId)).add(keys.sources(paperId));
        } else if (e.kind === "note.added") {
          stale.add(keys.notes(paperId));
        } else if (e.kind === "sources.added") {
          stale.add(keys.sources(paperId));
        } else if (RUN_BOUNDARY.includes(e.kind)) {
          stale.add(keys.paper(paperId)).add(keys.runs(paperId)).add(keys.versions(paperId)).add(keys.papers);
        }
      }
      stale.forEach((queryKey) => void client.invalidateQueries({ queryKey, exact: true }));
    };

    const flush = () => {
      batchTimer = 0;
      const batch = queue;
      queue = [];
      apply(batch);
      refresh(batch);
    };

    const connect = () => {
      source = new EventSource(urls.events(paperId, lastId.current));
      source.onopen = () => {
        failures = 0;
      };
      source.onmessage = (message: MessageEvent<string>) => {
        let event: unknown;
        try {
          event = JSON.parse(message.data);
        } catch {
          return;
        }
        if (!isRunEvent(event) || event.id <= lastId.current) return;
        lastId.current = event.id;
        queue.push(event);
        if (!batchTimer) batchTimer = window.setTimeout(flush, BATCH_MS);
      };
      source.onerror = () => {
        // The browser retries by itself while CONNECTING. Once it gives up, resume after the last event seen.
        if (stopped || source?.readyState !== EventSource.CLOSED) return;
        const wait = RETRY_MS[Math.min(failures++, RETRY_MS.length - 1)];
        retryTimer = window.setTimeout(connect, wait);
      };
    };

    connect();
    return () => {
      stopped = true;
      source?.close();
      window.clearTimeout(retryTimer);
      if (batchTimer) {
        window.clearTimeout(batchTimer);
        flush();
      }
    };
  }, [paperId, client]);

  return state;
}
