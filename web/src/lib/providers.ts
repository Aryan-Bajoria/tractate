import type { ModelEntry, Provider } from "./types";

const PRIVATE_HOST = /^(localhost|127\.|10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.|\[?::1\]?$|.*\.local$)/i;

/** Provider carries no `local` flag, so this reads it off the base URL: loopback, private ranges and .local names. */
export function isLocal(provider: Provider): boolean {
  try {
    return PRIVATE_HOST.test(new URL(provider.base_url).hostname);
  } catch {
    return false;
  }
}

export function providerPlace(provider: Provider): string {
  if (provider.kind === "demo") return "Built in, offline";
  return isLocal(provider) ? "Local" : "Cloud API";
}

export const enabledModels = (providers: readonly Provider[]): ModelEntry[] =>
  providers.flatMap((p) => p.models.filter((m) => m.enabled));
