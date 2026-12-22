// Wire types shared with the Rust server (server/src/models.rs). Keep both in step.

export type Id = string;
/** RFC 3339 UTC, e.g. "2026-12-22T08:40:00.000Z". */
export type Timestamp = string;

export interface ApiErrorBody {
  error: { code: string; message: string };
}

export type ExportFormat =
  | "pdf" | "tex" | "bib" | "zip" | "json"
  | "docx" | "odt" | "html" | "md" | "txt" | "epub" | "rtf";

export interface Operator {
  name: string | null;
  address: string | null;
  contact_email: string | null;
  privacy_email: string | null;
}

export interface AppConfig {
  brand: string;
  version: string;
  signup_enabled: boolean;
  /** Minimum age a person must confirm to register. */
  minimum_age: number;
  /** Whether the built-in offline demo provider may be added. */
  demo_provider: boolean;
  /** null means this server cannot render PDFs. */
  latex_engine: string | null;
  export_formats: ExportFormat[];
  legal: { terms_version: string; privacy_version: string };
  /** Optional analytics the operator configured. Load only after consent. */
  analytics: { script_url: string } | null;
  operator: Operator;
  research_backends: string[];
}

export type AcceptedDocument = "terms" | "privacy";

export interface User {
  id: Id;
  email: string;
  created_at: Timestamp;
  marketing_opt_in: boolean;
  /** Documents that changed since this person last agreed to them. Empty in the normal case. */
  must_accept: AcceptedDocument[];
}

export interface RegisterRequest {
  email: string;
  password: string;
  accept_terms: boolean;
  confirm_age: boolean;
  marketing_opt_in: boolean;
}

export interface LegalDocSummary {
  slug: string;
  title: string;
  version: string;
}
export interface LegalDoc extends LegalDocSummary {
  html: string;
}

export type ProviderKind = "anthropic" | "openai" | "demo";
export type Effort = "default" | "low" | "medium" | "high" | "max";

export interface ModelEntry {
  id: Id;
  provider_id: Id;
  /** The identifier sent to the provider's API. */
  model: string;
  /** Display name used for attribution. */
  label: string;
  effort: Effort;
  enabled: boolean;
}

export interface Provider {
  id: Id;
  name: string;
  kind: ProviderKind;
  base_url: string;
  has_key: boolean;
  /** Last four characters of the stored key. The key itself is never returned. */
  key_hint: string | null;
  max_concurrency: number;
  models: ModelEntry[];
}

export interface ProviderPreset {
  id: string;
  name: string;
  kind: ProviderKind;
  base_url: string;
  /** Runs on the user's own machine or network. */
  local: boolean;
  needs_key: boolean;
  suggested_models: string[];
  note: string;
}

export interface ProviderTest {
  ok: boolean;
  models: string[];
  error: string | null;
}

export type PaperStatus = "empty" | "running" | "ready" | "failed";

export interface PaperSummary {
  id: Id;
  title: string;
  thesis: string;
  status: PaperStatus;
  created_at: Timestamp;
  updated_at: Timestamp;
  head_seq: number;
  /** The version the last full run marked as final. */
  final_seq: number | null;
}

export type AuthorKind = "system" | "human" | "agent";

export interface Author {
  /** Stable per paper. Index into the attribution palette. */
  idx: number;
  kind: AuthorKind;
  label: string;
  model: string | null;
}

/** [author idx, length in UTF-16 code units]. Spans cover `tex` end to end, in order. */
export type Span = [number, number];

export type VersionKind = "template" | "agent" | "human" | "restore";

export interface Version {
  seq: number;
  /** 0 when created, +1 each time a later save replaces this version in place. */
  rev: number;
  author: number;
  message: string;
  kind: VersionKind;
  run_id: Id | null;
  created_at: Timestamp;
  words: number;
}

export interface VersionFull extends Version {
  tex: string;
  bib: string;
  spans: Span[];
}

export interface Section {
  /** Stable id, from the section's \label{sec:<slug>}. "abstract" for the abstract. */
  slug: string;
  title: string;
  words: number;
  /** 1-based line of the heading in `tex`. */
  line: number;
}

export type RunStatus = "queued" | "running" | "succeeded" | "failed" | "cancelled";
export type Depth = "quick" | "standard" | "deep";
export type IterateStrategy = "edit" | "critique" | "debate";

export interface WriteRunRequest {
  kind: "write";
  /** ModelEntry ids taking part. */
  models: Id[];
  /** Synthesises and edits. Defaults to the first model. */
  lead?: Id;
  depth: Depth;
  target_words: number;
  research: boolean;
}

export interface IterateRunRequest {
  kind: "iterate";
  /** "paper", "abstract" or a section slug. */
  target: string;
  instruction: string;
  strategy: IterateStrategy;
  models: Id[];
}

export type RunRequest = WriteRunRequest | IterateRunRequest;

export interface TokenUsage {
  input_tokens: number;
  output_tokens: number;
}

export interface Run {
  id: Id;
  paper_id: Id;
  kind: "write" | "iterate";
  status: RunStatus;
  phase: string | null;
  error: string | null;
  config: RunRequest;
  usage: TokenUsage;
  created_at: Timestamp;
  started_at: Timestamp | null;
  finished_at: Timestamp | null;
}

export interface PaperDetail {
  paper: PaperSummary;
  authors: Author[];
  head: VersionFull;
  sections: Section[];
  /** The queued or running run, if any. The editor is read-only while set. */
  active_run: Run | null;
}

export type EventKind =
  | "run.started" | "run.completed" | "run.failed" | "run.cancelled"
  | "phase.started" | "phase.completed"
  | "agent.started" | "agent.completed" | "agent.failed"
  | "note.added" | "sources.added" | "version.committed" | "compile.completed"
  | "warning";

/**
 * data by kind:
 *  run.started        { kind, models: string[] }
 *  run.completed      { seq, words, citations, versions }
 *  run.failed         { error }
 *  phase.started      { phase, label }            phase.completed { phase }
 *  agent.started      { task, section?, title? }  (author = the agent)
 *  agent.completed    { task, section?, input_tokens, output_tokens, ms }
 *  agent.failed       { task, section?, error, retry_with? }
 *  note.added         { note_id, kind, section?, excerpt }
 *  sources.added      { added, total }
 *  version.committed  { seq, message }
 *  compile.completed  { ok, errors }
 *  warning            { message }
 */
export interface RunEvent {
  id: number;
  run_id: Id;
  ts: Timestamp;
  kind: EventKind;
  author: number | null;
  data: Record<string, unknown>;
}

export type NoteKind =
  | "position" | "critique" | "brief" | "plan" | "review" | "editorial" | "thinking";

export interface Note {
  id: number;
  run_id: Id;
  kind: NoteKind;
  author: number;
  section: string | null;
  content: string;
  created_at: Timestamp;
}

export interface Source {
  key: string;
  title: string;
  authors: string[];
  year: number | null;
  venue: string | null;
  doi: string | null;
  url: string | null;
  abstract: string | null;
  origin: string;
  /** Referenced by a \cite in the head version. */
  cited: boolean;
}

export interface DiffSegment {
  op: "equal" | "insert" | "delete";
  text: string;
}

export interface Diff {
  from: number;
  to: number;
  segments: DiffSegment[];
}

export interface CompileError {
  line: number | null;
  message: string;
}

export interface CompileResult {
  ok: boolean;
  seq: number;
  errors: CompileError[];
  /** Tail of the engine log. */
  log: string;
  ms: number;
}

export interface SaveVersionRequest {
  tex: string;
  bib?: string;
  /** The seq the edit was based on. 409 `stale` if the head has moved. */
  base_seq: number;
  /** The rev of that version. 409 `stale` if another save has replaced it since. */
  base_rev?: number;
  message?: string;
}
