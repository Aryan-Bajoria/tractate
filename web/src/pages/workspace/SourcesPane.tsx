import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../lib/api";
import { keys } from "../../lib/queries";
import type { Source } from "../../lib/types";
import { Loading, Problem, Segmented } from "../../components/ui";

type Filter = "all" | "cited" | "uncited";

function authorLine(s: Source): string {
  const names = s.authors.length > 4 ? `${s.authors.slice(0, 3).join(", ")} and ${s.authors.length - 3} more` : s.authors.join(", ");
  return [names, s.year, s.venue].filter(Boolean).join(" · ");
}

export function SourcesPane({ paperId }: { paperId: string }) {
  const sources = useQuery({ queryKey: keys.sources(paperId), queryFn: () => api.sources(paperId) });
  const [filter, setFilter] = useState<Filter>("all");
  if (sources.isPending) return <Loading label="Loading sources" />;
  if (sources.isError) return <Problem error={sources.error} onRetry={() => void sources.refetch()} />;
  const all = sources.data;
  if (all.length === 0) {
    return <p className="p-5 text-ink-2">No sources yet. With literature search on, a run lists here what it found and which of it the paper cites.</p>;
  }
  const cited = all.filter((s) => s.cited).length;
  const shown = all.filter((s) => filter === "all" || (filter === "cited") === s.cited);
  return (
    <div className="p-4 sm:p-5">
      <div className="mb-4 flex flex-wrap items-center gap-3">
        <Segmented
          legend="Show sources"
          options={[["all", `All (${all.length})`], ["cited", `Cited (${cited})`], ["uncited", `Not cited (${all.length - cited})`]]}
          value={filter}
          onChange={setFilter}
        />
      </div>
      {shown.length === 0 && <p className="text-ink-2">No sources match this filter.</p>}
      <ul className="divide-y divide-rule">
        {shown.map((s) => (
          <li key={s.key} className="grid gap-1 py-3.5">
            <h3 className="text-base [overflow-wrap:anywhere]">{s.title}</h3>
            <p className="text-[0.9375rem] text-ink-2">{authorLine(s)}</p>
            <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
              <span className={`tag ${s.cited ? "!border-ink !text-ink" : ""}`}>{s.cited ? "Cited in the text" : "Not cited"}</span>
              <span className="text-ink-2">From {s.origin}</span>
              <span className="font-mono text-[0.8125rem] text-ink-2">{s.key}</span>
              {s.doi && (
                <a href={`https://doi.org/${s.doi}`} target="_blank" rel="noopener noreferrer" className="[overflow-wrap:anywhere]">
                  doi:{s.doi}<span className="sr-only"> (opens in a new tab)</span>
                </a>
              )}
              {!s.doi && s.url && (
                <a href={s.url} target="_blank" rel="noopener noreferrer" className="[overflow-wrap:anywhere]">
                  Link to source<span className="sr-only"> (opens in a new tab)</span>
                </a>
              )}
            </p>
            {s.abstract && (
              <details className="mt-1">
                <summary className="min-h-6 text-sm font-[560]">Abstract</summary>
                <p className="mt-1.5 max-w-[68ch] text-[0.9375rem] leading-relaxed">{s.abstract}</p>
              </details>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
