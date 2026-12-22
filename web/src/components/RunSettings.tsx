import { useId } from "react";
import type { Depth, Id, Provider } from "../lib/types";
import { enabledModels, providerPlace } from "../lib/providers";
import { useConfig } from "../lib/queries";
import { formatNumber } from "../lib/format";
import { Check } from "./ui";
import { MAX_WORDS, MIN_WORDS, type RunSettingsValue } from "./runSettingsState";

const DEPTHS: readonly (readonly [Depth, string, string])[] = [
  ["quick", "Quick", "One deliberation round, no peer review."],
  ["standard", "Standard", "Models critique each other's positions, and every section is peer-reviewed once."],
  ["deep", "Deep", "Two review rounds and a second literature pass."],
];

interface Props {
  providers: readonly Provider[];
  value: RunSettingsValue;
  onChange: (value: RunSettingsValue) => void;
}

export function ModelChecklist({ providers, selected, onChange, legend }: {
  providers: readonly Provider[]; selected: readonly Id[]; onChange: (ids: Id[]) => void; legend: string;
}) {
  const toggle = (id: Id, on: boolean) => onChange(on ? [...selected, id] : selected.filter((x) => x !== id));
  return (
    <fieldset className="grid gap-3">
      <legend className="mb-2 text-[0.9375rem] font-[560]">{legend}</legend>
      {providers.filter((p) => p.models.some((m) => m.enabled)).map((p) => (
        <div key={p.id} className="grid gap-1.5">
          <p className="text-sm text-ink-2"><span className="font-[560] text-ink">{p.name}</span> · {providerPlace(p)}</p>
          {p.models.filter((m) => m.enabled).map((m) => (
            <Check key={m.id} checked={selected.includes(m.id)} onChange={(e) => toggle(m.id, e.target.checked)}>
              {m.label}{" "}
              {m.model !== m.label && <span className="font-mono text-[0.8125rem] text-ink-2">{m.model}</span>}
            </Check>
          ))}
        </div>
      ))}
    </fieldset>
  );
}

/** The settings for a full write run: who takes part, who leads, how deep, how long, whether to search. */
export function RunSettings({ providers, value, onChange }: Props) {
  const id = useId();
  const backends = useConfig().data?.research_backends ?? [];
  const available = enabledModels(providers);
  const set = (patch: Partial<RunSettingsValue>) => onChange({ ...value, ...patch });
  return (
    <div className="grid gap-6">
      <ModelChecklist providers={providers} selected={value.models} onChange={(models) => set({ models })} legend="Models taking part" />

      <div className="grid gap-1">
        <label htmlFor={`${id}-lead`} className="text-[0.9375rem] font-[560]">Lead model</label>
        <select id={`${id}-lead`} className="input max-w-sm" value={value.lead ?? ""} disabled={value.models.length === 0} onChange={(e) => set({ lead: e.target.value })}>
          {available.filter((m) => value.models.includes(m.id)).map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
        </select>
        <p className="text-sm text-ink-2">Combines the positions, integrates the sections and makes the final edit.</p>
      </div>

      <fieldset className="grid gap-2">
        <legend className="mb-2 text-[0.9375rem] font-[560]">Depth</legend>
        {DEPTHS.map(([depth, label, line]) => (
          <label key={depth} className="flex items-start gap-2.5">
            <input type="radio" name={`${id}-depth`} className="check" checked={value.depth === depth} onChange={() => set({ depth })} />
            <span><span className="font-[560]">{label}.</span> {line}</span>
          </label>
        ))}
      </fieldset>

      <div className="grid gap-1">
        <label htmlFor={`${id}-words`} className="text-[0.9375rem] font-[560]">Target length in words</label>
        <input
          id={`${id}-words`} type="number" inputMode="numeric" className="input max-w-40" min={MIN_WORDS} max={MAX_WORDS} step={500}
          aria-describedby={`${id}-words-hint`} value={Number.isFinite(value.targetWords) ? value.targetWords : ""}
          onChange={(e) => set({ targetWords: e.target.valueAsNumber })}
        />
        <p id={`${id}-words-hint`} className="text-sm text-ink-2">Between {formatNumber(MIN_WORDS)} and {formatNumber(MAX_WORDS)}.</p>
      </div>

      <Check
        checked={value.research} onChange={(e) => set({ research: e.target.checked })}
        hint={backends.length > 0 ? `Sources come from ${backends.join(", ")}.` : undefined}
      >
        Search the scholarly literature for sources to cite
      </Check>
    </div>
  );
}

export function CostNotice() {
  return (
    <p className="note">
      A run calls the providers selected above with your own API keys. Those providers bill you directly.
      This product adds no fee.
    </p>
  );
}
