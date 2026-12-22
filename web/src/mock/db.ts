import type {
  Author, EventKind, Id, Note, NoteKind, PaperDetail, PaperSummary, Provider, Run, RunEvent, Section,
  Source, User, VersionFull, VersionKind,
} from "../lib/types";
import { applyChange, changedRange, rangesToSpans, spansToRanges } from "../lib/spans";
import { excerpt } from "../lib/format";

export interface MockUser extends Omit<User, "must_accept"> {
  password: string;
}

export interface MockPaper {
  user: Id;
  summary: PaperSummary;
  authors: Author[];
  /** Oldest first. */
  versions: VersionFull[];
  sources: Source[];
  notes: Note[];
  /** Oldest first. */
  runs: Run[];
  events: RunEvent[];
  /** The scripted run in progress: when it began and how many steps have played. */
  playing: { runId: Id; startedAt: number; done: number } | null;
}

export interface Db {
  counter: number;
  session: Id | null;
  users: MockUser[];
  providers: (Provider & { user: Id })[];
  papers: MockPaper[];
}

const KEY = "mock:db";

function load(): Db {
  try {
    const stored = localStorage.getItem(KEY);
    if (stored) return JSON.parse(stored) as Db;
  } catch {
    // Fall through to a fresh database.
  }
  return { counter: 100, session: null, users: [], providers: [], papers: [] };
}

export const db: Db = load();

let pending = 0;
const flush = () => {
  window.clearTimeout(pending);
  pending = 0;
  localStorage.setItem(KEY, JSON.stringify(db));
};
/** Persists soon; a scripted run touches the database many times a second. */
export function save(): void {
  if (!pending) pending = window.setTimeout(flush, 100);
}
window.addEventListener("pagehide", flush);

export const nextId = (prefix: string): Id => `${prefix}_${(++db.counter).toString(36)}`;
export const now = () => new Date().toISOString();

export class HttpError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

export const notFound = () => new HttpError(404, "not_found", "That could not be found.");

export function countWords(tex: string): number {
  const body = tex.slice(Math.max(0, tex.indexOf("\\begin{document}")));
  return body
    .replace(/%.*$/gm, " ")
    .replace(/\\(cite|label|ref|bibliography|bibliographystyle|begin|end)\{[^}]*\}/g, " ")
    .replace(/\\[a-zA-Z]+|[{}$\\]/g, " ")
    .split(/\s+/)
    .filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
}

export function parseSections(tex: string): Section[] {
  const lines = tex.split("\n");
  const marks: { slug: string; title: string; line: number }[] = [];
  lines.forEach((text, i) => {
    if (text.startsWith("\\begin{abstract}")) marks.push({ slug: "abstract", title: "Abstract", line: i + 1 });
    const m = /^\\section\{([^}]*)\}\s*\\label\{sec:([^}]*)\}/.exec(text);
    if (m) marks.push({ slug: m[2] as string, title: m[1] as string, line: i + 1 });
  });
  return marks.map((mark, i) => {
    const end = (marks[i + 1]?.line ?? lines.length + 1) - 1;
    let body = lines.slice(mark.line, end).join("\n");
    const stop = body.search(/\\end\{abstract\}|\\bibliographystyle/);
    if (stop !== -1) body = body.slice(0, stop);
    return { ...mark, words: countWords(`\\begin{document}${body}`) };
  });
}

export const head = (p: MockPaper): VersionFull => p.versions[p.versions.length - 1] as VersionFull;

export function detail(p: MockPaper): PaperDetail {
  const h = head(p);
  const active = p.runs.find((r) => r.status === "running" || r.status === "queued") ?? null;
  return { paper: p.summary, authors: p.authors, head: h, sections: parseSections(h.tex), active_run: active };
}

type Listener = (event: RunEvent) => void;
const listeners = new Map<Id, Set<Listener>>();

export function subscribe(paperId: Id, listener: Listener): () => void {
  const set = listeners.get(paperId) ?? new Set();
  listeners.set(paperId, set);
  set.add(listener);
  return () => set.delete(listener);
}

export function emit(
  p: MockPaper, runId: Id, kind: EventKind, author: number | null, data: Record<string, unknown>,
): void {
  const event: RunEvent = { id: ++db.counter, run_id: runId, ts: now(), kind, author, data };
  p.events.push(event);
  save();
  listeners.get(p.summary.id)?.forEach((l) => l(event));
}

export interface Edit {
  find: string;
  replace: string;
}

/** Commits a new head. `edits` are applied to the text in order; text they do not touch keeps its author. */
export function commit(
  p: MockPaper, author: number, kind: VersionKind, message: string, runId: Id | null,
  change: { edits?: Edit[]; tex?: string; bib?: string },
): VersionFull {
  const prev = head(p);
  let tex = prev.tex;
  let ranges = spansToRanges(prev.spans, prev.tex);
  const replace = (from: number, to: number, text: string) => {
    ranges = applyChange(ranges, from, to, text.length, author);
    tex = tex.slice(0, from) + text + tex.slice(to);
  };
  for (const edit of change.edits ?? []) {
    const at = tex.indexOf(edit.find);
    if (at !== -1) replace(at, at + edit.find.length, edit.replace);
  }
  if (change.tex !== undefined && change.tex !== tex) {
    const { from, toA, toB } = changedRange(tex, change.tex);
    replace(from, toA, change.tex.slice(from, toB));
  }
  const version: VersionFull = {
    seq: prev.seq + 1,
    rev: 0,
    author,
    message,
    kind,
    run_id: runId,
    created_at: now(),
    words: countWords(tex),
    tex,
    bib: change.bib ?? prev.bib,
    spans: rangesToSpans(ranges),
  };
  p.versions.push(version);
  touch(p, version.seq);
  if (runId) emit(p, runId, "version.committed", author, { seq: version.seq, message });
  return version;
}

export function touch(p: MockPaper, headSeq = p.summary.head_seq): void {
  p.summary = { ...p.summary, head_seq: headSeq, updated_at: now() };
  const cited = new Set([...head(p).tex.matchAll(/\\cite\{([^}]*)\}/g)].flatMap((m) => (m[1] as string).split(",")));
  p.sources = p.sources.map((s) => ({ ...s, cited: cited.has(s.key) }));
  save();
}

export function addNote(
  p: MockPaper, runId: Id, kind: NoteKind, author: number, section: string | null, content: string,
): void {
  const note: Note = { id: ++db.counter, run_id: runId, kind, author, section, content, created_at: now() };
  p.notes.push(note);
  emit(p, runId, "note.added", author, {
    note_id: note.id, kind, ...(section ? { section } : {}), excerpt: excerpt(content.replace(/[#*`]/g, ""), 90),
  });
}
