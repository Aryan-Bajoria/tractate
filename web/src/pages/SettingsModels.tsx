import { useId, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import { api } from "../lib/api";
import { keys, useConfig, useProviders } from "../lib/queries";
import { providerPlace } from "../lib/providers";
import type { Effort, ModelEntry, Provider, ProviderPreset, ProviderTest } from "../lib/types";
import { ConfirmDialog, Dialog, ErrorNote, Field, Loading, Problem } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";
import { PageFrame } from "../components/PageFrame";

const EFFORTS: readonly Effort[] = ["default", "low", "medium", "high", "max"];

function useRefreshProviders() {
  const client = useQueryClient();
  return () => client.invalidateQueries({ queryKey: keys.providers });
}

function ModelRow({ model }: { model: ModelEntry }) {
  const id = useId();
  const refresh = useRefreshProviders();
  const [label, setLabel] = useState(model.label);
  const update = useMutation({ mutationFn: (patch: Parameters<typeof api.updateModel>[1]) => api.updateModel(model.id, patch), onSuccess: refresh });
  const remove = useMutation({ mutationFn: () => api.deleteModel(model.id), onSuccess: refresh });
  const saveLabel = () => {
    const next = label.trim();
    if (next && next !== model.label) update.mutate({ label: next });
    else setLabel(model.label);
  };
  const busy = update.isPending || remove.isPending;
  return (
    <li className="grid gap-x-4 gap-y-2 py-3 sm:grid-cols-[minmax(0,1fr)_8.5rem_auto_auto] sm:items-end">
      <div className="grid gap-1">
        <label htmlFor={`${id}-label`} className="text-sm text-ink-2">
          Name shown as author of <span className="font-mono text-[0.8125rem] text-ink">{model.model}</span>
        </label>
        <input
          id={`${id}-label`} className="input" value={label} disabled={busy}
          onChange={(e) => setLabel(e.target.value)} onBlur={saveLabel}
          onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }}
        />
      </div>
      <div className="grid gap-1">
        <label htmlFor={`${id}-effort`} className="text-sm text-ink-2">Reasoning effort</label>
        <select id={`${id}-effort`} className="input" value={model.effort} disabled={busy} onChange={(e) => update.mutate({ effort: e.target.value as Effort })}>
          {EFFORTS.map((e) => <option key={e} value={e}>{e}</option>)}
        </select>
      </div>
      <label className="flex min-h-10 items-center gap-2">
        <input type="checkbox" className="check mt-0" checked={model.enabled} disabled={busy} onChange={(e) => update.mutate({ enabled: e.target.checked })} />
        Enabled
      </label>
      <button type="button" className="btn btn-quiet justify-self-start" disabled={busy} onClick={() => remove.mutate()}>
        <Trash2 size={16} aria-hidden="true" />Remove<span className="sr-only"> {model.label}</span>
      </button>
      <div className="sm:col-span-4" aria-live="polite">
        {update.isPending && <p className="text-sm text-ink-2">Saving…</p>}
        {update.isSuccess && !update.isPending && <p className="text-sm text-ok">Saved.</p>}
        <ErrorNote error={update.error ?? remove.error} />
      </div>
    </li>
  );
}

function AddModel({ provider, offered }: { provider: Provider; offered: readonly string[] }) {
  const id = useId();
  const refresh = useRefreshProviders();
  const [model, setModel] = useState("");
  const add = useMutation({
    mutationFn: (name: string) => api.addModel(provider.id, { model: name }),
    onSuccess: async () => {
      setModel("");
      await refresh();
    },
  });
  const have = new Set(provider.models.map((m) => m.model));
  const choices = offered.filter((m) => !have.has(m));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (model.trim()) add.mutate(model.trim());
  };
  return (
    <div className="grid gap-3 border-t border-rule pt-3">
      {choices.length > 0 && (
        <div>
          <p className="mb-1.5 text-sm text-ink-2">Available on this provider:</p>
          <ul className="flex flex-wrap gap-2">
            {choices.map((m) => (
              <li key={m}>
                <button type="button" className="btn btn-sm font-mono" disabled={add.isPending} onClick={() => add.mutate(m)}>
                  <span className="font-sans">Add</span> {m}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
      <form onSubmit={submit} className="flex flex-wrap items-end gap-2">
        <div className="grid min-w-0 grow gap-1 sm:max-w-sm">
          <label htmlFor={`${id}-model`} className="text-sm text-ink-2">Add a model by its id</label>
          <input id={`${id}-model`} className="input font-mono text-[0.875rem]" value={model} onChange={(e) => setModel(e.target.value)} autoComplete="off" spellCheck={false} />
        </div>
        <button type="submit" className="btn" disabled={add.isPending || model.trim() === ""}>Add model</button>
      </form>
      <ErrorNote error={add.error} />
    </div>
  );
}

function ProviderForm({ provider, preset, onDone }: { provider?: Provider; preset?: ProviderPreset; onDone: () => void }) {
  const refresh = useRefreshProviders();
  const [name, setName] = useState(provider?.name ?? preset?.name ?? "");
  const [baseUrl, setBaseUrl] = useState(provider?.base_url ?? preset?.base_url ?? "");
  const [apiKey, setApiKey] = useState("");
  const [parallel, setParallel] = useState(provider ? String(provider.max_concurrency) : "");
  const save = useMutation({
    mutationFn: () => {
      const max = Number(parallel);
      const shared = { name: name.trim(), base_url: baseUrl.trim(), ...(apiKey ? { api_key: apiKey } : {}), ...(max > 0 ? { max_concurrency: max } : {}) };
      return provider ? api.updateProvider(provider.id, shared) : api.createProvider({ ...shared, kind: preset?.kind ?? "openai" });
    },
    onSuccess: async () => {
      await refresh();
      onDone();
    },
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save.mutate();
  };
  const keyOptional = provider ? true : !(preset?.needs_key ?? false);
  return (
    <form onSubmit={submit} className="grid gap-4">
      {preset && <p className="note">{preset.local ? "Runs on your own machine or network. " : ""}{preset.note}</p>}
      <Field label="Name" required value={name} onChange={(e) => setName(e.target.value)} />
      <Field label="Base URL" type="url" required className="font-mono text-[0.875rem]" value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} spellCheck={false} />
      <Field
        label={provider ? "New API key" : keyOptional ? "API key (optional)" : "API key"}
        type="password"
        autoComplete="off"
        required={!keyOptional}
        hint={provider
          ? `Leave empty to keep the stored key${provider.key_hint ? ` ending in ${provider.key_hint}` : ""}. A stored key is never shown again.`
          : "Stored on the server and never shown again. Only its last four characters are displayed."}
        value={apiKey}
        onChange={(e) => setApiKey(e.target.value)}
      />
      <Field
        label="Maximum parallel requests" type="number" inputMode="numeric" min={1} className="max-w-32"
        hint={provider ? undefined : "Leave empty to use the server's default."}
        value={parallel} onChange={(e) => setParallel(e.target.value)}
      />
      <ErrorNote error={save.error} />
      <div className="flex flex-wrap justify-end gap-2">
        <button type="button" className="btn" onClick={onDone}>Cancel</button>
        <button type="submit" className="btn btn-primary" disabled={save.isPending}>
          {save.isPending ? "Saving…" : provider ? "Save provider" : "Add provider"}
        </button>
      </div>
    </form>
  );
}

function AddProviderDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const presets = useQuery({ queryKey: keys.presets, queryFn: api.presets, enabled: open, staleTime: Infinity });
  const [chosen, setChosen] = useState<string | null>(null);
  const list = (presets.data ?? []).filter((p) => p.kind !== "demo");
  const preset = list.find((p) => p.id === chosen);
  return (
    <Dialog open={open} onClose={onClose} title="Add a provider" wide>
      {presets.isPending ? <Loading label="Loading providers" />
        : presets.isError ? <Problem error={presets.error} onRetry={() => void presets.refetch()} />
        : (
          <div className="grid gap-5">
            <fieldset className="grid gap-2">
              <legend className="mb-2 text-[0.9375rem] font-[560]">Start from</legend>
              {list.map((p) => (
                <label key={p.id} className="flex items-start gap-2.5">
                  <input type="radio" name="preset" className="check" checked={chosen === p.id} onChange={() => setChosen(p.id)} />
                  <span>
                    <span className="font-[560]">{p.name}</span>{" "}
                    <span className="text-sm text-ink-2">· {p.local ? "Local" : p.base_url ? "Cloud API" : "Your own server"}</span>
                  </span>
                </label>
              ))}
            </fieldset>
            {preset && <ProviderForm key={preset.id} preset={preset} onDone={onClose} />}
          </div>
        )}
    </Dialog>
  );
}

function ProviderCard({ provider }: { provider: Provider }) {
  const refresh = useRefreshProviders();
  const [editing, setEditing] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [result, setResult] = useState<ProviderTest | null>(null);
  const test = useMutation({ mutationFn: () => api.testProvider(provider.id), onSuccess: setResult });
  const remove = useMutation({
    mutationFn: () => api.deleteProvider(provider.id),
    onSuccess: async () => {
      setConfirming(false);
      await refresh();
    },
  });
  const demo = provider.kind === "demo";
  return (
    <li className="panel p-4 sm:p-5">
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
        <div className="min-w-0">
          <h2 className="text-lg">{provider.name}</h2>
          <p className="mt-0.5 flex flex-wrap gap-x-3 text-sm text-ink-2">
            <span>{providerPlace(provider)}</span>
            {!demo && <span className="font-mono text-[0.8125rem] [overflow-wrap:anywhere]">{provider.base_url}</span>}
            {!demo && <span>{provider.has_key ? `Key ending in ${provider.key_hint ?? "…"}` : "No API key stored"}</span>}
            {!demo && <span>Up to {provider.max_concurrency} parallel requests</span>}
          </p>
          {demo && (
            <p className="mt-2 max-w-prose text-[0.9375rem]">
              Produces placeholder text, not a real paper. It is here so you can try the workflow without an API key.
            </p>
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          <button type="button" className="btn btn-sm" disabled={test.isPending} onClick={() => test.mutate()}>
            {test.isPending ? "Testing…" : "Test connection"}
          </button>
          {!demo && <button type="button" className="btn btn-sm" onClick={() => setEditing(true)}>Edit</button>}
          <button type="button" className="btn btn-sm" onClick={() => { remove.reset(); setConfirming(true); }}>Delete</button>
        </div>
      </div>
      <div aria-live="polite" className="mt-3 empty:hidden">
        {test.isError && <ErrorNote error={test.error} />}
        {result && !test.isPending && (result.ok
          ? <p className="note note-good">Connected. {result.models.length === 1 ? "1 model is" : `${result.models.length} models are`} available.</p>
          : <p className="note note-bad">Could not connect: {result.error ?? "the provider gave no reason."}</p>)}
      </div>
      <ul className="mt-2 divide-y divide-rule">
        {provider.models.map((m) => <ModelRow key={m.id} model={m} />)}
      </ul>
      {provider.models.length === 0 && <p className="py-3 text-[0.9375rem] text-ink-2">No models added yet. Test the connection to see what is available, or add one by id.</p>}
      <AddModel provider={provider} offered={result?.ok ? result.models : []} />
      <Dialog open={editing} onClose={() => setEditing(false)} title={`Edit ${provider.name}`}>
        <ProviderForm provider={provider} onDone={() => setEditing(false)} />
      </Dialog>
      <ConfirmDialog
        open={confirming} title="Delete this provider?" confirmLabel="Delete provider" cancelLabel="Keep provider" danger
        busy={remove.isPending} error={remove.error} onConfirm={() => remove.mutate()} onClose={() => setConfirming(false)}
      >
        <p>“{provider.name}”, its stored API key and its {provider.models.length === 1 ? "model" : `${provider.models.length} models`} will be removed. Papers already written are kept.</p>
      </ConfirmDialog>
    </li>
  );
}

export function SettingsModels() {
  usePageTitle("Models");
  const config = useConfig().data;
  const providers = useProviders();
  const client = useQueryClient();
  const refresh = useRefreshProviders();
  const [adding, setAdding] = useState(false);
  const addDemo = useMutation({
    mutationFn: async () => {
      const provider = await api.createProvider({ name: "Offline demo", kind: "demo", base_url: "" });
      if (provider.models.length > 0) return;
      // A new provider has no models yet: add the ones the demo preset suggests, or else the ones the provider reports.
      const presets = await client.fetchQuery({ queryKey: keys.presets, queryFn: api.presets, staleTime: Infinity });
      const suggested = presets.find((p) => p.kind === "demo")?.suggested_models ?? [];
      const models = suggested.length > 0 ? suggested : (await api.testProvider(provider.id)).models;
      for (const model of models) await api.addModel(provider.id, { model });
    },
    onSettled: refresh,
  });
  if (providers.isPending) return <Loading label="Loading your models" />;
  if (providers.isError) return <Problem error={providers.error} onRetry={() => void providers.refetch()} />;
  const hasDemo = providers.data.some((p) => p.kind === "demo");
  return (
    <PageFrame title="Models" action={<button type="button" className="btn btn-primary" onClick={() => setAdding(true)}>Add provider</button>}>
      <p className="mb-6 max-w-prose text-ink-2">
        Providers are the services or local servers that run models. Each model you enable can take part in a paper and is named as the author of what it writes.
      </p>
      {providers.data.length === 0 && (
        <p className="panel mb-4 p-5">No providers yet. Add one to connect a cloud API with your own key, or a model server on your machine.</p>
      )}
      <ul className="grid gap-4">
        {providers.data.map((p) => <ProviderCard key={p.id} provider={p} />)}
      </ul>
      {config?.demo_provider && !hasDemo && (
        <section className="mt-6 max-w-prose border-t border-rule pt-5" aria-labelledby="demo-heading">
          <h2 id="demo-heading" className="text-base">Try it without an API key</h2>
          <p className="mt-1 text-[0.9375rem]">
            The offline demo models produce placeholder text, not a real paper. They exist so you can try the workflow without an API key.
          </p>
          <ErrorNote error={addDemo.error} className="mt-2" />
          <button type="button" className="btn mt-3" disabled={addDemo.isPending} onClick={() => addDemo.mutate()}>
            Add the demo models
          </button>
        </section>
      )}
      <AddProviderDialog open={adding} onClose={() => setAdding(false)} />
    </PageFrame>
  );
}
