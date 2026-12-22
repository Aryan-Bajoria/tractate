import type { PaperStatus } from "./types";

export const STATUS_LABEL: Record<PaperStatus, string> = {
  empty: "Not written yet",
  running: "Run in progress",
  ready: "Ready",
  failed: "Last run failed",
};
