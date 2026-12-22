import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Search } from "lucide-react";
import { ApiError, api, errorMessage } from "../../lib/api";
import type { AuthorStyle } from "../../lib/attribution";
import { keys } from "../../lib/queries";
import { spansToRanges, type Range } from "../../lib/spans";
import type { PaperDetail } from "../../lib/types";
import { Editor, type CursorInfo, type EditorHandle } from "./Editor";
import { AuthorBadge } from "./AuthorBadge";
import { Legend } from "./Legend";

const AUTOSAVE_MS = 1500;
const NO_RANGES: Range[] = [];

type SaveState =
  | { kind: "clean" }
  | { kind: "dirty" }
  | { kind: "saving" }
  | { kind: "saved" }
  | { kind: "error"; message: string };

export interface EditorPaneHandle {
  jumpToLine: (line: number) => void;
  /** Saves pending edits now. Resolves false if the save failed. */
  flush: () => Promise<boolean>;
}

interface Props {
  ref?: Ref<EditorPaneHandle>;
  detail: PaperDetail;
  authors: Map<number, AuthorStyle>;
  /** True while a run is active: the text follows the models and cannot be edited. */
  locked: boolean;
}

type FileTab = "tex" | "bib";

export function EditorPane({ ref, detail, authors, locked }: Props) {
  const client = useQueryClient();
  const { paper, head } = detail;
  const tex = useRef<EditorHandle>(null);
  const bib = useRef<EditorHandle>(null);
  // The version the text in the editor is based on; the server refuses a save if its head is another.
  const base = useRef({ seq: head.seq, rev: head.rev });
  const dirty = useRef(false);
  const timer = useRef(0);
  const inFlight = useRef<Promise<boolean> | null>(null);
  const [file, setFile] = useState<FileTab>("tex");
  const [showAuthors, setShowAuthors] = useState(true);
  const [save, setSave] = useState<SaveState>({ kind: "clean" });
  const [stash, setStash] = useState<{ text: string; copy: "idle" | "done" | "failed" } | null>(null);
  const [cursor, setCursor] = useState<CursorInfo>({ line: 1, column: 1, author: null });
  const [hovered, setHovered] = useState<number | null>(null);
  const [legend, setLegend] = useState<{ ranges: Range[]; length: number }>({ ranges: NO_RANGES, length: 0 });
  const headRanges = useMemo(() => spansToRanges(head.spans, head.tex), [head.spans, head.tex]);

  const latestSave = useRef<() => Promise<boolean>>(() => Promise.resolve(true));
  const schedule = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void latestSave.current(), AUTOSAVE_MS);
  }, []);

  const saveNow = useCallback(async (): Promise<boolean> => {
    window.clearTimeout(timer.current);
    if (inFlight.current) await inFlight.current;
    if (!dirty.current) return true;
    const attempt = async () => {
      setSave({ kind: "saving" });
      const sentTex = tex.current?.getText() ?? "";
      const sentBib = bib.current?.getText() ?? "";
      try {
        const version = await api.saveVersion(paper.id, {
          tex: sentTex, bib: sentBib, base_seq: base.current.seq, base_rev: base.current.rev,
        });
        base.current = { seq: version.seq, rev: version.rev };
        const unchanged = tex.current?.getText() === sentTex && bib.current?.getText() === sentBib;
        dirty.current = !unchanged;
        setSave({ kind: unchanged ? "saved" : "dirty" });
        if (!unchanged) schedule();
        client.setQueryData<PaperDetail>(keys.paper(paper.id), (old) => old && { ...old, head: version });
        void client.invalidateQueries({ queryKey: keys.paper(paper.id) });
        return true;
      } catch (error) {
        if (error instanceof ApiError && error.code === "stale") {
          // Someone else moved the head. Set the unsaved text aside and load what is there now.
          setStash({ text: sentTex, copy: "idle" });
          dirty.current = false;
          setSave({ kind: "clean" });
          await client.invalidateQueries({ queryKey: keys.paper(paper.id) });
        } else {
          setSave({ kind: "error", message: errorMessage(error) });
        }
        return false;
      }
    };
    inFlight.current = attempt();
    try {
      return await inFlight.current;
    } finally {
      inFlight.current = null;
    }
  }, [client, paper.id, schedule]);
  useEffect(() => {
    latestSave.current = saveNow;
  }, [saveNow]);

  const onEdit = useCallback(() => {
    dirty.current = true;
    setSave({ kind: "dirty" });
    schedule();
  }, [schedule]);

  // Adopt a new head from the server unless it would overwrite typing that is not saved yet.
  useEffect(() => {
    if (locked && dirty.current) {
      // A run started while there were unsaved edits; keep them aside, since the models' text wins.
      window.clearTimeout(timer.current);
      setStash({ text: tex.current?.getText() ?? "", copy: "idle" });
      dirty.current = false;
      setSave({ kind: "clean" });
    }
    const sameTex = tex.current?.getText() === head.tex;
    const sameBib = bib.current?.getText() === head.bib;
    if (sameTex && sameBib) {
      tex.current?.setRanges(headRanges);
      base.current = { seq: head.seq, rev: head.rev };
    } else if (!dirty.current) {
      tex.current?.reset(head.tex, headRanges, locked);
      bib.current?.reset(head.bib, NO_RANGES);
      base.current = { seq: head.seq, rev: head.rev };
    }
  }, [head, headRanges, locked]);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  useImperativeHandle(ref, () => ({
    jumpToLine: (line) => {
      setFile("tex");
      // Wait for the tab to show, so the editor can measure and scroll.
      requestAnimationFrame(() => tex.current?.jumpToLine(line));
    },
    flush: saveNow,
  }), [saveNow]);

  const onRanges = useCallback((ranges: Range[], length: number) => setLegend({ ranges, length }), []);
  const shown = hovered ?? cursor.author;
  const active = file === "tex" ? tex : bib;
  const copyStash = async () => {
    if (!stash) return;
    const copy = await navigator.clipboard.writeText(stash.text).then(() => "done" as const, () => "failed" as const);
    setStash({ ...stash, copy });
  };

  return (
    <section aria-label="Editor" className="flex h-full min-h-0 flex-col bg-paper">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-rule px-2 py-1">
        <div role="group" aria-label="File" className="flex gap-0.5">
          {(["tex", "bib"] as const).map((f) => (
            <button
              key={f} type="button" aria-pressed={file === f} onClick={() => setFile(f)}
              className={`min-h-8 rounded-[0.3rem] px-2 font-mono text-[0.8125rem] ${file === f ? "bg-ink text-white" : "text-ink hover:bg-sunk"}`}
            >
              {f === "tex" ? "main.tex" : "references.bib"}
            </button>
          ))}
        </div>
        <label className="ml-auto flex min-h-8 items-center gap-2 text-sm">
          <input type="checkbox" className="check mt-0" checked={showAuthors} onChange={(e) => setShowAuthors(e.target.checked)} />
          Show authors
        </label>
        <button type="button" className="btn btn-quiet btn-icon btn-sm" aria-label="Find in text" onClick={() => active.current?.openSearch()}>
          <Search size={16} aria-hidden="true" />
        </button>
      </div>

      {showAuthors && file === "tex" && <Legend ranges={legend.ranges} length={legend.length} authors={authors} />}

      {locked && (
        <p className="border-b border-rule bg-warn-soft px-3 py-1.5 text-sm text-warn">
          Read-only while the run is active, because the models are writing this text. You can edit when it finishes or after you stop it.
        </p>
      )}
      {stash && (
        <div role="alert" className="grid gap-1.5 border-b border-rule bg-warn-soft px-3 py-1.5 text-sm text-warn">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <p className="grow">The paper changed before your last edit was saved, so that edit was not applied. The latest version is loaded.</p>
            <button type="button" className="btn btn-sm" onClick={() => void copyStash()}>
              {stash.copy === "done" ? "Copied" : "Copy my unsaved text"}
            </button>
            <button type="button" className="btn btn-sm" onClick={() => setStash(null)}>Dismiss</button>
          </div>
          {stash.copy === "failed" && (
            <label className="grid gap-1">
              Copying was blocked by the browser. Select your text here:
              <textarea readOnly rows={4} className="input font-mono text-[0.8125rem] text-ink" value={stash.text} />
            </label>
          )}
        </div>
      )}

      <div className={`min-h-0 grow ${showAuthors ? "" : "attr-off"}`}>
        <div className="h-full" hidden={file !== "tex"}>
          <Editor
            ref={tex} label="LaTeX source, main.tex" initialText={head.tex} initialRanges={headRanges} authors={authors}
            readOnly={locked} onEdit={onEdit} onSave={() => void saveNow()} onCursor={setCursor} onHover={setHovered} onRanges={onRanges}
          />
        </div>
        <div className="h-full" hidden={file !== "bib"}>
          <Editor
            ref={bib} label="Bibliography, references.bib" initialText={head.bib} initialRanges={NO_RANGES} authors={authors}
            readOnly={locked} onEdit={onEdit} onSave={() => void saveNow()}
          />
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-x-4 gap-y-0.5 border-t border-rule bg-ground px-3 py-1 text-[0.8125rem] text-ink-2">
        {file === "tex" && (
          <>
            <span>Line {cursor.line}, column {cursor.column}</span>
            <span className="flex items-center gap-1.5" data-testid="author-at">
              {hovered !== null ? "Under pointer:" : "At cursor:"}
              {shown === null
                ? <span>no author recorded</span>
                : <span className="text-ink"><AuthorBadge style={authors.get(shown)} /></span>}
            </span>
          </>
        )}
        <span className="ml-auto flex items-center gap-2" role="status" data-testid="save-state">
          {locked ? `Version ${head.seq}`
            : save.kind === "saving" ? "Saving…"
            : save.kind === "saved" ? `Saved as version ${head.seq}`
            : save.kind === "dirty" ? "Unsaved changes"
            : save.kind === "error" ? <span className="font-[560] text-danger">Couldn’t save: {save.message}</span>
            : `Version ${head.seq}`}
          {save.kind === "error" && <button type="button" className="btn btn-sm" onClick={() => void saveNow()}>Save again</button>}
        </span>
      </div>
    </section>
  );
}
