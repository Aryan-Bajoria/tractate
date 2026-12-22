import { useRef, useState } from "react";
import { Link } from "react-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import { api } from "../lib/api";
import { keys, useProviders } from "../lib/queries";
import { enabledModels } from "../lib/providers";
import { excerpt, formatDateTime } from "../lib/format";
import type { PaperSummary } from "../lib/types";
import { STATUS_LABEL } from "../lib/labels";
import { ConfirmDialog, Loading, Problem } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";
import { PageFrame } from "../components/PageFrame";

function EmptyState() {
  const providers = useProviders();
  const models = enabledModels(providers.data ?? []).length;
  return (
    <div className="panel max-w-2xl p-6">
      <h2 className="text-lg">No papers yet</h2>
      <p className="mt-1 text-ink-2">A paper takes two steps.</p>
      <ol className="mt-5 grid gap-5">
        <li className="grid gap-1.5">
          <h3 className="text-base">1. Add a model</h3>
          <p>Connect a provider with your own API key, or a model running on your machine. Add several and they work on the paper together.</p>
          <p>
            {models > 0
              ? <span className="text-ok">{models === 1 ? "1 model is" : `${models} models are`} ready. </span>
              : null}
            <Link to="/app/settings/models">{models > 0 ? "Manage models" : "Add a model"}</Link>
          </p>
        </li>
        <li className="grid gap-1.5">
          <h3 className="text-base">2. Enter a thesis</h3>
          <p>The models debate it, search the literature, draft and review each section, and combine the result into one cited paper.</p>
          <p><Link to="/app/new">Start a paper</Link></p>
        </li>
      </ol>
    </div>
  );
}

export function Papers() {
  usePageTitle("Papers");
  const client = useQueryClient();
  const papers = useQuery({ queryKey: keys.papers, queryFn: api.papers });
  const [deleting, setDeleting] = useState<PaperSummary | null>(null);
  const links = useRef(new Map<string, HTMLAnchorElement>());
  const newLink = useRef<HTMLAnchorElement>(null);
  const remove = useMutation({
    mutationFn: (p: PaperSummary) => api.deletePaper(p.id),
    onSuccess: async (_, removed) => {
      const list = papers.data ?? [];
      const next = list[list.findIndex((p) => p.id === removed.id) + 1] ?? list.find((p) => p.id !== removed.id);
      setDeleting(null);
      await client.invalidateQueries({ queryKey: keys.papers });
      // The row that held focus is gone; move to its neighbour so the keyboard position is not lost.
      (next ? links.current.get(next.id) : newLink.current)?.focus();
    },
  });

  if (papers.isPending) return <Loading label="Loading your papers" />;
  if (papers.isError) return <Problem error={papers.error} onRetry={() => void papers.refetch()} />;
  const list = [...papers.data].sort((a, b) => b.created_at.localeCompare(a.created_at));
  return (
    <PageFrame title="Papers" action={<Link ref={newLink} to="/app/new" className="btn btn-primary">New paper</Link>}>
      {list.length === 0 ? <EmptyState /> : (
        <ul className="panel divide-y divide-rule">
          {list.map((p) => (
            <li key={p.id} className="grid grid-cols-[1fr_auto] items-start gap-x-4 gap-y-1 px-4 py-3.5 sm:px-5">
              <div className="min-w-0">
                <Link
                  ref={(el) => { if (el) links.current.set(p.id, el); else links.current.delete(p.id); }}
                  to={`/app/p/${p.id}`}
                  className="text-[1.0625rem] font-[560] text-ink [overflow-wrap:anywhere]"
                >
                  {p.title}
                </Link>
                <p className="mt-0.5 text-[0.9375rem] text-ink-2 [overflow-wrap:anywhere]">{excerpt(p.thesis, 180)}</p>
                <p className="mt-1.5 flex flex-wrap gap-x-3 text-sm text-ink-2">
                  <span className="font-[560] text-ink">{STATUS_LABEL[p.status]}</span>
                  <span>Updated {formatDateTime(p.updated_at)}</span>
                </p>
              </div>
              <button type="button" className="btn btn-quiet btn-icon" aria-label={`Delete ${p.title}`} onClick={() => { remove.reset(); setDeleting(p); }}>
                <Trash2 size={18} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      <ConfirmDialog
        open={deleting !== null}
        title="Delete this paper?"
        confirmLabel="Delete paper"
        cancelLabel="Keep paper"
        danger
        busy={remove.isPending}
        error={remove.error}
        onConfirm={() => deleting && remove.mutate(deleting)}
        onClose={() => setDeleting(null)}
      >
        <p>“{deleting?.title}” and its whole version history will be deleted. This cannot be undone.</p>
      </ConfirmDialog>
    </PageFrame>
  );
}
