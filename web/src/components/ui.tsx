import {
  useEffect, useId, useRef,
  type InputHTMLAttributes, type KeyboardEvent, type ReactNode, type TextareaHTMLAttributes,
} from "react";
import { X } from "lucide-react";
import { errorMessage } from "../lib/api";
import { panelId, tabId } from "./tabs";

export function Loading({ label }: { label: string }) {
  return <p role="status" className="p-6 text-ink-2">{label}…</p>;
}

export function ErrorNote({ error, className = "" }: { error: unknown; className?: string }) {
  if (!error) return null;
  return <p role="alert" className={`note note-bad ${className}`}>{errorMessage(error)}</p>;
}

export function Problem({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  return (
    <div className="m-6 flex max-w-xl flex-wrap items-center gap-3">
      <ErrorNote error={error} className="grow" />
      {onRetry && <button type="button" className="btn" onClick={onRetry}>Try again</button>}
    </div>
  );
}

interface FieldProps {
  label: ReactNode;
  hint?: ReactNode;
  error?: string | null;
}

function useFieldIds(hint: ReactNode, error: string | null | undefined) {
  const id = useId();
  const described = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean).join(" ");
  return { id, described: described || undefined };
}

function FieldFrame({ id, label, hint, error, children }: FieldProps & { id: string; children: ReactNode }) {
  return (
    <div className="grid gap-1">
      <label htmlFor={id} className="text-[0.9375rem] font-[560]">{label}</label>
      {children}
      {hint && <p id={`${id}-hint`} className="text-sm text-ink-2">{hint}</p>}
      {error && <p id={`${id}-error`} className="text-sm font-[560] text-danger">{error}</p>}
    </div>
  );
}

export function Field({ label, hint, error, className = "", ...input }: FieldProps & InputHTMLAttributes<HTMLInputElement>) {
  const { id, described } = useFieldIds(hint, error);
  return (
    <FieldFrame id={id} label={label} hint={hint} error={error}>
      <input id={id} className={`input ${className}`} aria-describedby={described} aria-invalid={error ? true : undefined} {...input} />
    </FieldFrame>
  );
}

export function TextArea({ label, hint, error, className = "", ...input }: FieldProps & TextareaHTMLAttributes<HTMLTextAreaElement>) {
  const { id, described } = useFieldIds(hint, error);
  return (
    <FieldFrame id={id} label={label} hint={hint} error={error}>
      <textarea id={id} className={`input ${className}`} aria-describedby={described} aria-invalid={error ? true : undefined} {...input} />
    </FieldFrame>
  );
}

export function Check({ children, hint, ...input }: { children: ReactNode; hint?: ReactNode } & InputHTMLAttributes<HTMLInputElement>) {
  const id = useId();
  return (
    <div className="flex items-start gap-2.5">
      <input id={id} type="checkbox" className="check" aria-describedby={hint ? `${id}-hint` : undefined} {...input} />
      <div>
        <label htmlFor={id} className="block min-h-6">{children}</label>
        {hint && <p id={`${id}-hint`} className="text-sm text-ink-2">{hint}</p>}
      </div>
    </div>
  );
}

/** Marks anything a model wrote. */
export function AiTag() {
  return <span className="tag" title="Written by an AI model">AI</span>;
}

interface DialogProps {
  open: boolean;
  onClose: () => void;
  title: string;
  children: ReactNode;
  wide?: boolean;
}

/** A modal on the native dialog element: it traps focus, closes on Escape and returns focus to the opener. */
export function Dialog({ open, onClose, title, children, wide }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (open && !el.open) el.showModal();
    if (!open && el.open) el.close();
  }, [open]);
  return (
    // The backdrop click is a mouse convenience; Escape and the close button cover the keyboard.
    <dialog
      ref={ref}
      className={`dialog ${wide ? "dialog-wide" : ""}`}
      aria-labelledby={titleId}
      onClose={onClose}
      onClick={(e) => { if (e.target === e.currentTarget) onClose(); }}
    >
      {open && (
        <div className="grid max-h-[calc(100dvh-1.5rem)] grid-rows-[auto_1fr]">
          <div className="flex items-start justify-between gap-4 px-5 pt-4">
            <h2 id={titleId} className="text-lg">{title}</h2>
            <button type="button" className="btn btn-quiet btn-icon btn-sm" aria-label="Close" onClick={onClose}>
              <X size={18} aria-hidden="true" />
            </button>
          </div>
          <div className="overflow-y-auto px-5 pb-5 pt-3">{children}</div>
        </div>
      )}
    </dialog>
  );
}

interface ConfirmProps {
  open: boolean;
  title: string;
  children: ReactNode;
  confirmLabel: string;
  cancelLabel?: string;
  danger?: boolean;
  busy?: boolean;
  error?: unknown;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmDialog(p: ConfirmProps) {
  return (
    <Dialog open={p.open} onClose={p.onClose} title={p.title}>
      <div className="grid gap-4">
        <div className="text-[0.9375rem]">{p.children}</div>
        <ErrorNote error={p.error} />
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className="btn" onClick={p.onClose}>{p.cancelLabel ?? "Cancel"}</button>
          <button type="button" className={`btn ${p.danger ? "btn-danger" : "btn-primary"}`} disabled={p.busy} onClick={p.onConfirm}>
            {p.confirmLabel}
          </button>
        </div>
      </div>
    </Dialog>
  );
}

export interface TabDef<T extends string> {
  id: T;
  label: string;
  badge?: string | number;
}

interface TabsProps<T extends string> {
  label: string;
  idBase: string;
  tabs: readonly TabDef<T>[];
  value: T;
  onChange: (id: T) => void;
}

/** A tab list with arrow-key movement. The caller renders the panels with `tabPanelProps`. */
export function Tabs<T extends string>({ label, idBase, tabs, value, onChange }: TabsProps<T>) {
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const at = tabs.findIndex((t) => t.id === value);
    const to = e.key === "ArrowRight" ? at + 1
      : e.key === "ArrowLeft" ? at - 1
      : e.key === "Home" ? 0
      : e.key === "End" ? tabs.length - 1
      : null;
    if (to === null) return;
    e.preventDefault();
    const next = tabs[(to + tabs.length) % tabs.length];
    if (!next) return;
    onChange(next.id);
    document.getElementById(tabId(idBase, next.id))?.focus();
  };
  return (
    <div role="tablist" aria-label={label} tabIndex={-1} onKeyDown={onKeyDown} className="flex min-w-0 gap-0.5 overflow-x-auto px-2">
      {tabs.map((t) => {
        const selected = t.id === value;
        return (
          <button
            key={t.id}
            type="button"
            role="tab"
            id={tabId(idBase, t.id)}
            aria-selected={selected}
            aria-controls={panelId(idBase, t.id)}
            tabIndex={selected ? 0 : -1}
            onClick={() => onChange(t.id)}
            className={`-mb-px flex min-h-10 shrink-0 items-center gap-1.5 border-b-2 px-2.5 text-[0.9375rem] -outline-offset-2 ${
              selected ? "border-ink font-[650] text-ink" : "border-transparent font-[480] text-ink-2 hover:text-ink"
            }`}
          >
            {t.label}
            {t.badge !== undefined && <span className="text-xs font-[480] text-ink-2">{t.badge}</span>}
          </button>
        );
      })}
    </div>
  );
}

interface SegmentedProps<T extends string> {
  legend: string;
  options: readonly (readonly [T, string])[];
  value: T;
  onChange: (value: T) => void;
}

/** A small set of exclusive choices, as native radio buttons styled as one control. */
export function Segmented<T extends string>({ legend, options, value, onChange }: SegmentedProps<T>) {
  const name = useId();
  return (
    <fieldset className="inline-flex flex-wrap rounded-[0.4rem] border border-edge bg-paper p-0.5">
      <legend className="sr-only">{legend}</legend>
      {options.map(([id, label]) => (
        <label
          key={id}
          className={`flex min-h-7 items-center rounded-[0.25rem] px-2.5 text-sm has-focus-visible:outline-2 has-focus-visible:outline-offset-1 has-focus-visible:outline-accent ${
            id === value ? "bg-ink font-[560] text-white" : "text-ink hover:bg-sunk"
          }`}
        >
          <input type="radio" className="sr-only" name={name} checked={id === value} onChange={() => onChange(id)} />
          {label}
        </label>
      ))}
    </fieldset>
  );
}
