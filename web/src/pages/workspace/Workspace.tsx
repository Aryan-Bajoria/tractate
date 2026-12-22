import { useMemo, useRef, useState, useSyncExternalStore, type KeyboardEvent, type PointerEvent } from "react";
import { Link, useParams, useSearchParams } from "react-router";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import { api } from "../../lib/api";
import { authorStyles } from "../../lib/attribution";
import type { DescribeContext } from "../../lib/describe";
import { keys, useConfig } from "../../lib/queries";
import { phaseLabel } from "../../lib/runState";
import type { PaperDetail, WriteRunRequest } from "../../lib/types";
import { tabPanelProps } from "../../components/tabs";
import { ConfirmDialog, ErrorNote, Loading, Problem, Tabs, type TabDef } from "../../components/ui";
import { usePageTitle } from "../../lib/pageTitle";
import { STATUS_LABEL } from "../../lib/labels";
import { ActivityPane } from "./ActivityPane";
import { ExportMenu, IterateDialog, RunDialog } from "./dialogs";
import { EditorPane, type EditorPaneHandle } from "./EditorPane";
import { HistoryPane } from "./HistoryPane";
import { PdfPane } from "./PdfPane";
import { SourcesPane } from "./SourcesPane";
import { ThinkingPane } from "./ThinkingPane";
import { useRunEvents } from "./useRunEvents";

type TabId = "editor" | "pdf" | "activity" | "thinking" | "sources" | "history";
const SIDE_TABS: readonly TabDef<TabId>[] = [
  { id: "pdf", label: "PDF" },
  { id: "activity", label: "Activity" },
  { id: "thinking", label: "Thinking" },
  { id: "sources", label: "Sources" },
  { id: "history", label: "History" },
];
const ALL_TABS: readonly TabDef<TabId>[] = [{ id: "editor", label: "Editor" }, ...SIDE_TABS];
const TABS = "ws";
const SPLIT_KEY = "workspace-split";
const WIDE = "(min-width: 1024px)";

function useWide(): boolean {
  return useSyncExternalStore(
    (notify) => {
      const query = window.matchMedia(WIDE);
      query.addEventListener("change", notify);
      return () => query.removeEventListener("change", notify);
    },
    () => window.matchMedia(WIDE).matches,
  );
}

const clampSplit = (n: number) => Math.min(75, Math.max(25, Math.round(n)));

function useSplit() {
  const [split, setSplit] = useState(() => clampSplit(Number(localStorage.getItem(SPLIT_KEY)) || 52));
  const update = (n: number) => {
    const next = clampSplit(n);
    setSplit(next);
    localStorage.setItem(SPLIT_KEY, String(next));
  };
  return [split, update] as const;
}

function TitleField({ detail }: { detail: PaperDetail }) {
  const client = useQueryClient();
  const { paper } = detail;
  const [title, setTitle] = useState(paper.title);
  const rename = useMutation({
    mutationFn: (next: string) => api.renamePaper(paper.id, next),
    onSuccess: (summary) => {
      client.setQueryData<PaperDetail>(keys.paper(paper.id), (old) => old && { ...old, paper: summary });
      void client.invalidateQueries({ queryKey: keys.papers });
    },
    onError: () => setTitle(paper.title),
  });
  const commit = () => {
    const next = title.trim();
    if (next && next !== paper.title) rename.mutate(next);
    else setTitle(paper.title);
  };
  return (
    <div className="min-w-0 grow basis-64">
      <h1 className="text-base">
        <input
          aria-label="Paper title"
          className="w-full min-w-0 truncate rounded-[0.3rem] border border-transparent bg-transparent px-1.5 py-0.5 text-[1.0625rem] font-[560] hover:border-edge focus:border-edge focus:bg-paper"
          value={title}
          disabled={rename.isPending}
          onChange={(e) => setTitle(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") setTitle(paper.title);
          }}
        />
      </h1>
      <div aria-live="polite" className="px-1.5 text-sm">
        {rename.isPending && <span className="text-ink-2">Saving title…</span>}
        {rename.isError && <span className="font-[560] text-danger">The title was not saved: {rename.error.message}</span>}
      </div>
    </div>
  );
}

function Loaded({ detail }: { detail: PaperDetail }) {
  const { paper, head, sections, authors, active_run: activeRun } = detail;
  usePageTitle(paper.title);
  const client = useQueryClient();
  const config = useConfig().data;
  const run = useRunEvents(paper.id);
  const runs = useQuery({ queryKey: keys.runs(paper.id), queryFn: () => api.runs(paper.id) });
  const wide = useWide();
  const [split, setSplit] = useSplit();
  const [params, setParams] = useSearchParams();
  const editor = useRef<EditorPaneHandle>(null);
  const grid = useRef<HTMLDivElement>(null);
  const [dialog, setDialog] = useState<"run" | "iterate" | "stop" | null>(null);
  const [seen, setSeen] = useState<ReadonlySet<TabId>>(new Set());
  const [watched, setWatched] = useState(false);
  const locked = activeRun !== null;

  const requested = ALL_TABS.find((t) => t.id === params.get("tab"))?.id;
  const tab: TabId = wide ? (requested && requested !== "editor" ? requested : "pdf") : requested ?? "editor";
  const setTab = (next: TabId) => setParams({ tab: next }, { replace: true });
  if (!seen.has(tab)) setSeen(new Set(seen).add(tab));
  // Announce run progress only for runs that were active while this page was open, not for history replayed on load.
  if (locked && !watched) setWatched(true);

  const styles = useMemo(() => authorStyles(authors), [authors]);
  const ctx = useMemo<DescribeContext>(() => ({
    authorLabel: (idx) => (idx === null ? "The pipeline" : styles.get(idx)?.author.label ?? `Author ${idx}`),
    sectionTitle: (slug) => sections.find((s) => s.slug === slug)?.title ?? null,
  }), [styles, sections]);

  const refresh = () => {
    void client.invalidateQueries({ queryKey: keys.paper(paper.id), exact: true });
    void client.invalidateQueries({ queryKey: keys.runs(paper.id), exact: true });
    void client.invalidateQueries({ queryKey: keys.papers });
  };
  const cancel = useMutation({
    mutationFn: () => api.cancelRun(activeRun?.id ?? ""),
    onSuccess: () => {
      setDialog(null);
      refresh();
    },
  });
  const started = () => {
    setDialog(null);
    refresh();
    setTab("activity");
  };
  const flush = () => editor.current?.flush() ?? Promise.resolve(true);

  const writeRuns = (runs.data ?? []).filter((r) => r.kind === "write");
  const neverFinished = runs.isSuccess && !writeRuns.some((r) => r.status === "succeeded");
  const canRun = !locked && neverFinished;
  const canIterate = !locked && paper.status !== "empty" && sections.length > 0;
  const previous = writeRuns[0]?.config as WriteRunRequest | undefined;

  const jumpToLine = (line: number) => {
    if (!wide) setTab("editor");
    editor.current?.jumpToLine(line);
  };
  const onSeparatorKey = (e: KeyboardEvent) => {
    const step = e.key === "ArrowLeft" ? -2 : e.key === "ArrowRight" ? 2 : 0;
    if (e.key === "Home") setSplit(25);
    else if (e.key === "End") setSplit(75);
    else if (step) setSplit(split + step);
    else return;
    e.preventDefault();
  };
  const onSeparatorDrag = (e: PointerEvent<HTMLDivElement>) => {
    if (!e.currentTarget.hasPointerCapture(e.pointerId) || !grid.current) return;
    const box = grid.current.getBoundingClientRect();
    setSplit(((e.clientX - box.left) / box.width) * 100);
  };

  const pane = (id: TabId, title: string, body: React.ReactNode) => (
    <div key={id} {...tabPanelProps(TABS, id, tab === id)} className="min-h-0 grow overflow-y-auto -outline-offset-2">
      <h2 className="sr-only">{title}</h2>
      {seen.has(id) && body}
    </div>
  );

  return (
    <div className="flex min-h-0 grow flex-col">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-rule bg-paper px-3 py-1.5 sm:px-4">
        <Link to="/app" className="btn btn-quiet btn-sm -ml-1.5 text-ink-2" aria-label="Back to papers">
          <ArrowLeft size={16} aria-hidden="true" />Papers
        </Link>
        <TitleField key={paper.title} detail={detail} />
        <p className="text-sm text-ink-2" data-testid="paper-status">
          {locked ? `Run in progress${activeRun.phase ? ` · ${phaseLabel(activeRun.phase)}` : ""}` : STATUS_LABEL[paper.status]}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          {locked && <button type="button" className="btn btn-sm" onClick={() => setDialog("stop")}>Stop run</button>}
          {canRun && <button type="button" className="btn btn-sm btn-primary" onClick={() => setDialog("run")}>Run</button>}
          {canIterate && <button type="button" className="btn btn-sm" onClick={() => setDialog("iterate")}>Iterate</button>}
          <ExportMenu paperId={paper.id} formats={config?.export_formats ?? []} />
        </div>
      </div>

      {!wide && (
        <div className="border-b border-rule bg-paper">
          <Tabs label="Workspace panels" idBase={TABS} tabs={ALL_TABS} value={tab} onChange={setTab} />
        </div>
      )}

      <div
        ref={grid}
        className="min-h-0 grow lg:grid lg:grid-cols-[var(--split)_0.5rem_minmax(0,1fr)]"
        style={{ "--split": `${split}%` } as React.CSSProperties}
      >
        <div
          {...(wide ? {} : tabPanelProps(TABS, "editor", tab === "editor"))}
          className="h-full min-h-0 min-w-0 -outline-offset-2"
        >
          <h2 className="sr-only">Editor</h2>
          <EditorPane ref={editor} detail={detail} authors={styles} locked={locked} />
        </div>
        {wide && (
          <div
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize the editor and the side panel"
            aria-valuemin={25}
            aria-valuemax={75}
            aria-valuenow={split}
            tabIndex={0}
            className="cursor-col-resize touch-none border-x border-rule bg-ground -outline-offset-2 hover:bg-sunk"
            onKeyDown={onSeparatorKey}
            onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
            onPointerMove={onSeparatorDrag}
          />
        )}
        <div className="flex h-full min-h-0 min-w-0 flex-col bg-paper" hidden={!wide && tab === "editor"}>
          {wide && (
            <div className="border-b border-rule">
              <Tabs label="Side panel" idBase={TABS} tabs={SIDE_TABS} value={tab} onChange={setTab} />
            </div>
          )}
          {pane("pdf", "PDF preview", (
            <PdfPane paperId={paper.id} head={head} running={locked} engine={config?.latex_engine ?? null} onJumpToLine={jumpToLine} />
          ))}
          {pane("activity", "Activity", (
            <ActivityPane
              run={run} authors={styles} ctx={ctx} active={locked}
              onStop={() => setDialog("stop")}
              onStartAgain={() => setDialog(run.kind === "iterate" ? "iterate" : "run")}
            />
          ))}
          {pane("thinking", "Thinking", <ThinkingPane paperId={paper.id} authors={styles} sections={sections} />)}
          {pane("sources", "Sources", <SourcesPane paperId={paper.id} />)}
          {pane("history", "History", (
            <HistoryPane paperId={paper.id} headSeq={head.seq} finalSeq={paper.final_seq} authors={styles} canRestore={!locked} />
          ))}
        </div>
      </div>

      <p className="sr-only" role="status" aria-live="polite">{watched ? run.announcement : ""}</p>

      <RunDialog open={dialog === "run"} onClose={() => setDialog(null)} paperId={paper.id} previous={previous} beforeStart={flush} onStarted={started} />
      <IterateDialog open={dialog === "iterate"} onClose={() => setDialog(null)} paperId={paper.id} sections={sections} beforeStart={flush} onStarted={started} />
      <ConfirmDialog
        open={dialog === "stop"} title="Stop this run?" confirmLabel="Stop run" cancelLabel="Keep running"
        busy={cancel.isPending} error={cancel.error} onConfirm={() => cancel.mutate()} onClose={() => setDialog(null)}
      >
        <p>The models stop working on the paper. Versions saved so far are kept. Requests already sent to your providers may still be billed by them.</p>
      </ConfirmDialog>
      <ErrorNote error={runs.error} className="m-2" />
    </div>
  );
}

export default function Workspace() {
  const { id = "" } = useParams();
  const detail = useQuery({ queryKey: keys.paper(id), queryFn: () => api.paper(id) });
  if (detail.isPending) return <Loading label="Opening the paper" />;
  if (detail.isError) return <Problem error={detail.error} onRetry={() => void detail.refetch()} />;
  return <Loaded key={id} detail={detail.data} />;
}
