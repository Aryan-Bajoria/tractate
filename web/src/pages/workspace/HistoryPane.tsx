import { useEffect, useMemo, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { api } from "../../lib/api";
import type { AuthorStyle } from "../../lib/attribution";
import { diffTotals, foldDiff } from "../../lib/diffView";
import { formatDateTime, formatNumber } from "../../lib/format";
import { keys } from "../../lib/queries";
import { spansToRanges } from "../../lib/spans";
import type { Diff, Version } from "../../lib/types";
import { ConfirmDialog, Loading, Problem, Segmented } from "../../components/ui";
import { AuthorBadge } from "./AuthorBadge";
import { Editor } from "./Editor";

interface Props {
  paperId: string;
  headSeq: number;
  finalSeq: number | null;
  authors: Map<number, AuthorStyle>;
  /** False while a run is active. */
  canRestore: boolean;
}

type Mode = "text" | "previous" | "current";

function DiffView({ diff }: { diff: Diff }) {
  const parts = useMemo(() => foldDiff(diff.segments), [diff]);
  const totals = diffTotals(diff.segments);
  const [open, setOpen] = useState<ReadonlySet<number>>(new Set());
  if (totals.inserted === 0 && totals.deleted === 0) {
    return <p className="p-4 text-ink-2">Versions {diff.from} and {diff.to} have the same text. Only the bibliography or the message differs.</p>;
  }
  return (
    <div className="p-4">
      <p className="mb-3 text-sm text-ink-2">
        From version {diff.from} to version {diff.to}:{" "}
        <ins className="bg-transparent font-[560] text-ink no-underline">{formatNumber(totals.inserted)} words added</ins>,{" "}
        <del className="bg-transparent font-[560] text-ink no-underline">{formatNumber(totals.deleted)} words removed</del>.
        Added text is <span className="diff"><ins>underlined</ins></span>, removed text is <span className="diff"><del>struck through</del></span>.
      </p>
      <div className="diff font-mono text-[0.8125rem] leading-[1.65] whitespace-pre-wrap [overflow-wrap:anywhere]">
        {parts.map((part, i) => {
          if (part.kind === "gap") {
            return open.has(i) ? <span key={i}>{part.text}</span> : (
              <button key={i} type="button" className="btn btn-sm my-1.5 flex font-sans" onClick={() => setOpen(new Set(open).add(i))}>
                Show {formatNumber(part.words)} unchanged words
              </button>
            );
          }
          if (part.op === "insert") return <ins key={i}>{part.text}</ins>;
          if (part.op === "delete") return <del key={i}>{part.text}</del>;
          return <span key={i}>{part.text}</span>;
        })}
      </div>
    </div>
  );
}

function VersionRecord({ paperId, version, previous, headSeq, finalSeq, authors, canRestore, onBack, onRestored }: Props & {
  version: Version; previous: Version | undefined; onBack: () => void; onRestored: (seq: number) => void;
}) {
  const client = useQueryClient();
  const heading = useRef<HTMLHeadingElement>(null);
  const [mode, setMode] = useState<Mode>("text");
  const [confirming, setConfirming] = useState(false);
  const isHead = version.seq === headSeq;
  const effective: Mode = (mode === "previous" && !previous) || (mode === "current" && isHead) ? "text" : mode;
  const [from, to] = effective === "previous" ? [previous?.seq ?? 0, version.seq] : [version.seq, headSeq];
  const full = useQuery({
    queryKey: keys.version(paperId, version.seq),
    queryFn: () => api.version(paperId, version.seq),
    enabled: effective === "text",
  });
  const diff = useQuery({
    queryKey: keys.diff(paperId, from, to),
    queryFn: () => api.diff(paperId, from, to),
    enabled: effective !== "text",
  });
  const ranges = useMemo(() => (full.data ? spansToRanges(full.data.spans, full.data.tex) : []), [full.data]);
  const restore = useMutation({
    mutationFn: () => api.restore(paperId, version.seq),
    onSuccess: async (restored) => {
      setConfirming(false);
      await Promise.all([
        client.invalidateQueries({ queryKey: keys.paper(paperId), exact: true }),
        client.invalidateQueries({ queryKey: keys.versions(paperId), exact: true }),
      ]);
      onRestored(restored.seq);
    },
  });
  // Opening a version moves focus to it, so the record is the next thing read and the next Tab stop.
  useEffect(() => {
    heading.current?.focus();
  }, [version.seq]);

  const options: [Mode, string][] = [["text", "Text"]];
  if (previous) options.push(["previous", `Changes from version ${previous.seq}`]);
  if (!isHead) options.push(["current", "Changes to current"]);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="grid gap-2 border-b border-rule p-3">
        <button type="button" className="btn btn-quiet btn-sm justify-self-start @2xl:sr-only @2xl:focus-visible:not-sr-only" onClick={onBack}>
          <ArrowLeft size={16} aria-hidden="true" />All versions
        </button>
        <h3 ref={heading} tabIndex={-1} className="text-base outline-none">
          Version {version.seq}
          {isHead && <span className="tag ml-2 align-middle">Current</span>}
          {version.seq === finalSeq && <span className="tag ml-2 align-middle !border-ink !text-ink">Final</span>}
        </h3>
        <p className="text-[0.9375rem] [overflow-wrap:anywhere]">{version.message}</p>
        <p className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-sm text-ink-2">
          <span className="text-ink"><AuthorBadge style={authors.get(version.author)} fallback={`Author ${version.author}`} /></span>
          <time dateTime={version.created_at}>{formatDateTime(version.created_at)}</time>
          <span>{formatNumber(version.words)} words</span>
        </p>
        <div className="flex flex-wrap items-center justify-between gap-2">
          {options.length > 1 && <Segmented legend="Show" options={options} value={effective} onChange={setMode} />}
          {!isHead && (canRestore
            ? <button type="button" className="btn btn-sm" onClick={() => { restore.reset(); setConfirming(true); }}>Restore this version</button>
            : <p className="text-sm text-ink-2">Versions can be restored once the run has ended.</p>)}
        </div>
      </div>
      <div className="min-h-0 grow overflow-y-auto">
        {effective === "text" ? (
          full.isPending ? <Loading label="Loading version" />
            : full.isError ? <Problem error={full.error} onRetry={() => void full.refetch()} />
            : <Editor key={`${version.seq}-${full.data.created_at}`} label={`LaTeX source of version ${version.seq}, read-only`} initialText={full.data.tex} initialRanges={ranges} authors={authors} readOnly />
        ) : (
          diff.isPending ? <Loading label="Comparing versions" />
            : diff.isError ? <Problem error={diff.error} onRetry={() => void diff.refetch()} />
            : <DiffView diff={diff.data} />
        )}
      </div>
      <ConfirmDialog
        open={confirming} title={`Restore version ${version.seq}?`} confirmLabel="Restore version" cancelLabel="Keep current"
        busy={restore.isPending} error={restore.error} onConfirm={() => restore.mutate()} onClose={() => setConfirming(false)}
      >
        <p>This saves a new version with the text of version {version.seq}. Nothing is deleted: the current version stays in the history.</p>
      </ConfirmDialog>
    </div>
  );
}

export function HistoryPane(props: Props) {
  const { paperId, headSeq, finalSeq, authors } = props;
  const versions = useQuery({ queryKey: keys.versions(paperId), queryFn: () => api.versions(paperId) });
  const [selected, setSelected] = useState<number | null>(null);
  const rows = useRef(new Map<number, HTMLButtonElement>());
  if (versions.isPending) return <Loading label="Loading history" />;
  if (versions.isError) return <Problem error={versions.error} onRetry={() => void versions.refetch()} />;
  const list = [...versions.data].sort((a, b) => b.seq - a.seq);
  const at = list.findIndex((v) => v.seq === selected);
  const current = list[at];
  return (
    <div className="@container h-full min-h-0">
      <div className="grid h-full min-h-0 @2xl:grid-cols-[17rem_minmax(0,1fr)]">
        <div className={`min-h-0 overflow-y-auto border-rule @2xl:border-r ${current ? "hidden @2xl:block" : ""}`}>
          <ol aria-label="Versions, newest first">
            {list.map((v) => (
              <li key={v.seq} className="border-b border-rule">
                <button
                  type="button"
                  ref={(el) => { if (el) rows.current.set(v.seq, el); else rows.current.delete(v.seq); }}
                  aria-current={v.seq === selected ? "true" : undefined}
                  onClick={() => setSelected(v.seq)}
                  className={`grid w-full gap-0.5 px-3 py-2.5 text-left -outline-offset-2 hover:bg-sunk ${v.seq === selected ? "bg-sunk shadow-[inset_3px_0_0_var(--color-ink)]" : ""}`}
                >
                  <span className="flex flex-wrap items-center gap-x-2 text-sm">
                    <span className={v.seq === selected ? "font-[650] underline underline-offset-[0.25em]" : "font-[560]"}>Version {v.seq}</span>
                    {v.seq === headSeq && <span className="tag">Current</span>}
                    {v.seq === finalSeq && <span className="tag !border-ink !text-ink">Final</span>}
                  </span>
                  <span className="text-[0.9375rem] [overflow-wrap:anywhere]">{v.message}</span>
                  <span className="text-sm"><AuthorBadge style={authors.get(v.author)} fallback={`Author ${v.author}`} /></span>
                  <span className="text-sm text-ink-2">{formatDateTime(v.created_at)} · {formatNumber(v.words)} words</span>
                </button>
              </li>
            ))}
          </ol>
        </div>
        {current ? (
          <VersionRecord
            {...props}
            version={current}
            previous={list[at + 1]}
            onBack={() => {
              const seq = current.seq;
              setSelected(null);
              requestAnimationFrame(() => rows.current.get(seq)?.focus());
            }}
            onRestored={setSelected}
          />
        ) : (
          <p className="hidden p-5 text-ink-2 @2xl:block">Select a version to read it, see who wrote what, or compare it with another.</p>
        )}
      </div>
    </div>
  );
}
