import type { RunEvent } from "../lib/types";
import { db, subscribe } from "./db";
import { MOCK_MARKER } from "./fixtures";
import { handle } from "./handlers";
import { resumeAll } from "./run";

const LATENCY_MS = 40;

function isApi(url: URL): boolean {
  return url.origin === location.origin && url.pathname.startsWith("/api/");
}

function installFetch(): void {
  const real = window.fetch.bind(window);
  window.fetch = async (input, init) => {
    const request = new Request(input, init);
    const url = new URL(request.url);
    if (!isApi(url)) return real(input, init);
    const raw = await request.text();
    const body = raw ? (JSON.parse(raw) as Record<string, unknown>) : {};
    await new Promise((resolve) => setTimeout(resolve, LATENCY_MS));
    const answer = handle(request.method, url, body);
    return answer.body === undefined
      ? new Response(null, { status: answer.status })
      : Response.json(answer.body, { status: answer.status });
  };
}

/** Stands in for EventSource on /api/papers/{id}/events: replays stored events, then follows live ones. */
class MockEventSource extends EventTarget {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSED = 2;
  readonly url: string;
  readonly withCredentials = false;
  readyState = MockEventSource.CONNECTING;
  onopen: ((e: Event) => void) | null = null;
  onmessage: ((e: MessageEvent<string>) => void) | null = null;
  onerror: ((e: Event) => void) | null = null;
  private unsubscribe: (() => void) | null = null;

  constructor(url: string | URL) {
    super();
    this.url = String(url);
    const parsed = new URL(this.url, location.origin);
    const paperId = decodeURIComponent(parsed.pathname.split("/")[3] ?? "");
    const after = Number(parsed.searchParams.get("after")) || 0;
    window.setTimeout(() => {
      if (this.readyState === MockEventSource.CLOSED) return;
      const paper = db.papers.find((p) => p.summary.id === paperId && p.user === db.session);
      if (!paper) {
        this.readyState = MockEventSource.CLOSED;
        this.fire("error", new Event("error"));
        return;
      }
      this.readyState = MockEventSource.OPEN;
      this.fire("open", new Event("open"));
      paper.events.filter((e) => e.id > after).forEach((e) => this.send(e));
      this.unsubscribe = subscribe(paperId, (e) => this.send(e));
    }, LATENCY_MS);
  }

  private fire(type: "open" | "message" | "error", event: Event): void {
    this[`on${type}`]?.(event as MessageEvent<string>);
    this.dispatchEvent(event);
  }

  private send(event: RunEvent): void {
    if (this.readyState !== MockEventSource.OPEN) return;
    this.fire("message", new MessageEvent("message", { data: JSON.stringify(event), lastEventId: String(event.id) }));
  }

  close(): void {
    this.readyState = MockEventSource.CLOSED;
    this.unsubscribe?.();
  }
}

export function installMock(): void {
  installFetch();
  window.EventSource = MockEventSource as unknown as typeof EventSource;
  resumeAll();
  console.info(`API mock active (${MOCK_MARKER}). Nothing is sent to a server.`);
}
