import { useState } from "react";
import { formatNumber } from "../lib/format";
import { enabledModels } from "../lib/providers";
import type { Depth, Id, Provider, WriteRunRequest } from "../lib/types";

export const MIN_WORDS = 1500;
export const MAX_WORDS = 12000;

export interface RunSettingsValue {
  models: Id[];
  lead: Id | null;
  depth: Depth;
  targetWords: number;
  research: boolean;
}

export function useRunSettings(providers: readonly Provider[], initial?: WriteRunRequest) {
  const available = enabledModels(providers);
  const [value, setValue] = useState<RunSettingsValue>(() => ({
    models: initial?.models.filter((id) => available.some((m) => m.id === id)) ?? available.map((m) => m.id),
    lead: initial?.lead ?? null,
    depth: initial?.depth ?? "standard",
    targetWords: initial?.target_words ?? 4000,
    research: initial?.research ?? true,
  }));
  const models = value.models.filter((id) => available.some((m) => m.id === id));
  const lead = value.lead && models.includes(value.lead) ? value.lead : models[0] ?? null;
  const problems = [
    models.length === 0 ? "Choose at least one model." : null,
    value.targetWords < MIN_WORDS || value.targetWords > MAX_WORDS || !Number.isFinite(value.targetWords)
      ? `Set a target length between ${formatNumber(MIN_WORDS)} and ${formatNumber(MAX_WORDS)} words.`
      : null,
  ].filter((p): p is string => p !== null);
  const request: WriteRunRequest = {
    kind: "write", models, ...(lead ? { lead } : {}), depth: value.depth, target_words: value.targetWords, research: value.research,
  };
  return { value: { ...value, models, lead }, setValue, problems, request };
}
