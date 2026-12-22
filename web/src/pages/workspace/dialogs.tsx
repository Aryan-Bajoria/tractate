import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useMutation } from "@tanstack/react-query";
import { ChevronDown } from "lucide-react";
import { api, urls } from "../../lib/api";
import { enabledModels } from "../../lib/providers";
import { useProviders } from "../../lib/queries";
import type { ExportFormat, Id, IterateStrategy, Provider, Section, WriteRunRequest } from "../../lib/types";
import { Dialog, ErrorNote, Loading, Problem, TextArea } from "../../components/ui";
import { CostNotice, ModelChecklist, RunSettings } from "../../components/RunSettings";
import { useRunSettings } from "../../components/runSettingsState";
import { Link } from "react-router";

const NO_MODELS = (
  <p>
    No model is set up and switched on. <Link to="/app/settings/models">Open model settings</Link>
  </p>
);

interface RunDialogProps {
  open: boolean;
  onClose: () => void;
  paperId: Id;
  previous: WriteRunRequest | undefined;
  /** Saves pending edits first, so the run starts from what is on screen. */
  beforeStart: () => Promise<boolean>;
  onStarted: () => void;
}

function RunForm({ providers, paperId, previous, beforeStart, onStarted, onClose }: RunDialogProps & { providers: Provider[] }) {
  const settings = useRunSettings(providers, previous);
  const [tried, setTried] = useState(false);
  const start = useMutation({
    mutationFn: async () => {
      if (!(await beforeStart())) throw new Error("Your latest edits could not be saved, so the run was not started.");
      return api.startRun(paperId, settings.request);
    },
    onSuccess: onStarted,
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setTried(true);
    if (settings.problems.length === 0) start.mutate();
  };
  return (
    <form onSubmit={submit} className="grid gap-5">
      <RunSettings providers={providers} value={settings.value} onChange={settings.setValue} />
      <CostNotice />
      {tried && settings.problems.map((p) => <p key={p} role="alert" className="text-sm font-[560] text-danger">{p}</p>)}
      <ErrorNote error={start.error} />
      <div className="flex flex-wrap justify-end gap-2">
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className="btn btn-primary" disabled={start.isPending}>{start.isPending ? "Starting…" : "Start run"}</button>
      </div>
    </form>
  );
}

function WithProviders({ children }: { children: (providers: Provider[]) => React.ReactNode }) {
  const providers = useProviders();
  if (providers.isPending) return <Loading label="Loading your models" />;
  if (providers.isError) return <Problem error={providers.error} onRetry={() => void providers.refetch()} />;
  return enabledModels(providers.data).length === 0 ? NO_MODELS : children(providers.data);
}

export function RunDialog(props: RunDialogProps) {
  return (
    <Dialog open={props.open} onClose={props.onClose} title="Run settings" wide>
      <WithProviders>{(providers) => <RunForm {...props} providers={providers} />}</WithProviders>
    </Dialog>
  );
}

const STRATEGIES: readonly (readonly [IterateStrategy, string, string])[] = [
  ["edit", "Edit", "One model rewrites the target."],
  ["critique", "Critique", "One model reviews the target, another revises it."],
  ["debate", "Debate", "Each selected model writes its own version, and a judge merges the best."],
];

interface IterateDialogProps {
  open: boolean;
  onClose: () => void;
  paperId: Id;
  sections: Section[];
  beforeStart: () => Promise<boolean>;
  onStarted: () => void;
}

function IterateForm({ providers, paperId, sections, beforeStart, onStarted, onClose }: IterateDialogProps & { providers: Provider[] }) {
  const id = useId();
  const available = enabledModels(providers);
  const [target, setTarget] = useState("paper");
  const [instruction, setInstruction] = useState("");
  const [strategy, setStrategy] = useState<IterateStrategy>("edit");
  const [one, setOne] = useState<Id>(available[0]?.id ?? "");
  const [many, setMany] = useState<Id[]>(available.map((m) => m.id));
  const [tried, setTried] = useState(false);
  const models = strategy === "edit" ? (one ? [one] : []) : many;
  const start = useMutation({
    mutationFn: async () => {
      if (!(await beforeStart())) throw new Error("Your latest edits could not be saved, so the run was not started.");
      return api.startRun(paperId, { kind: "iterate", target, instruction: instruction.trim(), strategy, models });
    },
    onSuccess: onStarted,
  });
  const noInstruction = instruction.trim() === "";
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setTried(true);
    if (!noInstruction && models.length > 0) start.mutate();
  };
  return (
    <form onSubmit={submit} className="grid gap-5">
      <div className="grid gap-1">
        <label htmlFor={`${id}-target`} className="text-[0.9375rem] font-[560]">What to change</label>
        <select id={`${id}-target`} className="input" value={target} onChange={(e) => setTarget(e.target.value)}>
          <option value="paper">Whole paper</option>
          <option value="abstract">Abstract</option>
          {sections.filter((s) => s.slug !== "abstract").map((s) => <option key={s.slug} value={s.slug}>Section: {s.title}</option>)}
        </select>
      </div>
      <TextArea
        label="Instruction" rows={3} required
        hint="Say what should change, for example: shorten this by a third and keep every citation."
        error={tried && noInstruction ? "Write an instruction for the models." : null}
        value={instruction} onChange={(e) => setInstruction(e.target.value)}
      />
      <fieldset className="grid gap-2">
        <legend className="mb-2 text-[0.9375rem] font-[560]">Strategy</legend>
        {STRATEGIES.map(([value, label, line]) => (
          <label key={value} className="flex items-start gap-2.5">
            <input type="radio" name={`${id}-strategy`} className="check" checked={strategy === value} onChange={() => setStrategy(value)} />
            <span><span className="font-[560]">{label}.</span> {line}</span>
          </label>
        ))}
      </fieldset>
      {strategy === "edit" ? (
        <fieldset className="grid gap-2">
          <legend className="mb-2 text-[0.9375rem] font-[560]">Model</legend>
          {available.map((m) => (
            <label key={m.id} className="flex items-start gap-2.5">
              <input type="radio" name={`${id}-model`} className="check" checked={one === m.id} onChange={() => setOne(m.id)} />
              {m.label}
            </label>
          ))}
        </fieldset>
      ) : (
        <ModelChecklist providers={providers} selected={many} onChange={setMany} legend="Models" />
      )}
      <CostNotice />
      {tried && models.length === 0 && <p role="alert" className="text-sm font-[560] text-danger">Choose at least one model.</p>}
      <ErrorNote error={start.error} />
      <div className="flex flex-wrap justify-end gap-2">
        <button type="button" className="btn" onClick={onClose}>Cancel</button>
        <button type="submit" className="btn btn-primary" disabled={start.isPending}>{start.isPending ? "Starting…" : "Start iteration"}</button>
      </div>
    </form>
  );
}

export function IterateDialog(props: IterateDialogProps) {
  return (
    <Dialog open={props.open} onClose={props.onClose} title="Iterate on the paper" wide>
      <WithProviders>{(providers) => <IterateForm {...props} providers={providers} />}</WithProviders>
    </Dialog>
  );
}

const FORMAT_LABEL: Record<ExportFormat, string> = {
  pdf: "PDF",
  tex: "LaTeX source (.tex)",
  bib: "Bibliography (.bib)",
  zip: "Everything (.zip)",
  json: "JSON",
  docx: "Word (.docx)",
  odt: "OpenDocument (.odt)",
  html: "HTML",
  md: "Markdown (.md)",
  txt: "Plain text (.txt)",
  epub: "EPUB",
  rtf: "Rich text (.rtf)",
};

/** A disclosure list of plain download links, one per format the server offers. */
export function ExportMenu({ paperId, formats }: { paperId: Id; formats: readonly ExportFormat[] }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const listId = useId();
  useEffect(() => {
    if (!open) return;
    const outside = (e: Event) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [open]);
  if (formats.length === 0) return null;
  return (
    <div
      ref={root} className="relative"
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !open) return;
        setOpen(false);
        button.current?.focus();
      }}
    >
      <button ref={button} type="button" className="btn btn-sm" aria-expanded={open} aria-controls={listId} onClick={() => setOpen(!open)}>
        Export<ChevronDown size={16} aria-hidden="true" />
      </button>
      <ul id={listId} hidden={!open} aria-label="Export formats" className="panel absolute right-0 z-30 mt-1 w-56 py-1 shadow-[0_0.75rem_2rem_-0.75rem_rgb(21_23_26/0.4)]">
        {formats.map((f) => (
          <li key={f}>
            <a href={urls.exportPaper(paperId, f)} download className="flex min-h-9 items-center px-3 text-[0.9375rem] text-ink no-underline hover:bg-sunk" onClick={() => setOpen(false)}>
              {FORMAT_LABEL[f] ?? f}
            </a>
          </li>
        ))}
      </ul>
    </div>
  );
}

