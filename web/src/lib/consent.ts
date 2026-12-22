import type { AppConfig } from "./types";

export type CookieChoice = "acknowledged" | "essential" | "analytics";

export interface StoredChoice {
  choice: CookieChoice;
  /** When the choice was made, RFC 3339. */
  at: string;
}

const KEY = "cookie-choice";
const CHOICES: readonly string[] = ["acknowledged", "essential", "analytics"];

export function readChoice(): StoredChoice | null {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (typeof stored !== "object" || stored === null) return null;
    const { choice, at } = stored as Record<string, unknown>;
    return typeof choice === "string" && CHOICES.includes(choice) && typeof at === "string"
      ? { choice: choice as CookieChoice, at }
      : null;
  } catch {
    return null;
  }
}

export function storeChoice(choice: CookieChoice): StoredChoice {
  const stored = { choice, at: new Date().toISOString() };
  try {
    localStorage.setItem(KEY, JSON.stringify(stored));
  } catch {
    // Storage can be unavailable (private mode); the notice then shows again next visit.
  }
  return stored;
}

/** The operator's analytics script, if it is served from this origin. Any other origin is ignored: the page makes no third-party requests. */
export function analyticsScript(config: AppConfig): string | null {
  const url = config.analytics?.script_url;
  if (!url) return null;
  try {
    return new URL(url, location.href).origin === location.origin ? url : null;
  } catch {
    return null;
  }
}

/** With analytics configured, only an explicit analytics-or-not answer counts. */
export function needsChoice(config: AppConfig, stored: StoredChoice | null): boolean {
  if (!stored) return true;
  return analyticsScript(config) !== null && stored.choice === "acknowledged";
}

const SCRIPT_ID = "operator-analytics";

/** Adds the operator's analytics script. Call only after the person chose "Allow analytics". */
export function loadAnalytics(scriptUrl: string): void {
  if (document.getElementById(SCRIPT_ID)) return;
  const script = document.createElement("script");
  script.id = SCRIPT_ID;
  script.src = scriptUrl;
  script.async = true;
  document.head.append(script);
}
