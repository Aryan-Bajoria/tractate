import { useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { keys, useProviders } from "../lib/queries";
import { enabledModels } from "../lib/providers";
import type { Id, Provider } from "../lib/types";
import { ErrorNote, Field, Loading, Problem, TextArea } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";
import { PageFrame } from "../components/PageFrame";
import { CostNotice, RunSettings } from "../components/RunSettings";
import { useRunSettings } from "../components/runSettingsState";

function NewPaperForm({ providers }: { providers: Provider[] }) {
  const client = useQueryClient();
  const navigate = useNavigate();
  const settings = useRunSettings(providers);
  const [thesis, setThesis] = useState("");
  const [title, setTitle] = useState("");
  const [tried, setTried] = useState(false);
  // Kept so that retrying after a failed run start does not create the paper twice.
  const [created, setCreated] = useState<Id | null>(null);
  const start = useMutation({
    mutationFn: async () => {
      const id = created ?? (await api.createPaper({ thesis: thesis.trim(), ...(title.trim() ? { title: title.trim() } : {}) })).paper.id;
      setCreated(id);
      await api.startRun(id, settings.request);
      return id;
    },
    onSuccess: (id) => {
      void client.invalidateQueries({ queryKey: keys.papers });
      void navigate(`/app/p/${id}?tab=activity`);
    },
  });
  const noThesis = thesis.trim() === "";
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setTried(true);
    if (noThesis || settings.problems.length > 0) return;
    start.mutate();
  };
  return (
    <form onSubmit={submit} className="grid gap-8">
      <div className="grid gap-4">
        <TextArea
          label="Thesis"
          hint="The claim the paper should argue and test. One to several sentences."
          error={tried && noThesis ? "Enter a thesis to start." : null}
          rows={5}
          className="text-[1.0625rem] leading-relaxed"
          required
          disabled={created !== null}
          value={thesis}
          onChange={(e) => setThesis(e.target.value)}
        />
        <Field
          label={<>Title <span className="font-[420] text-ink-2">(optional)</span></>}
          hint="Leave empty and the paper is named after the thesis. You can rename it later."
          disabled={created !== null}
          value={title}
          onChange={(e) => setTitle(e.target.value)}
        />
      </div>
      <section aria-labelledby="run-settings" className="grid gap-5 border-t border-rule pt-6">
        <h2 id="run-settings" className="text-lg">Run settings</h2>
        <RunSettings providers={providers} value={settings.value} onChange={settings.setValue} />
      </section>
      <div className="grid gap-3 border-t border-rule pt-6">
        <CostNotice />
        {tried && settings.problems.map((p) => <p key={p} role="alert" className="text-sm font-[560] text-danger">{p}</p>)}
        {start.isError && (
          <div className="grid gap-2">
            <ErrorNote error={start.error} />
            {created && (
              <p className="text-[0.9375rem]">
                The paper was created, but the run did not start. Try again, or <Link to={`/app/p/${created}`}>open the paper</Link>.
              </p>
            )}
          </div>
        )}
        <div>
          <button type="submit" className="btn btn-primary" disabled={start.isPending}>
            {start.isPending ? "Starting…" : "Start writing"}
          </button>
        </div>
      </div>
    </form>
  );
}

export function NewPaper() {
  usePageTitle("New paper");
  const providers = useProviders();
  if (providers.isPending) return <Loading label="Loading your models" />;
  if (providers.isError) return <Problem error={providers.error} onRetry={() => void providers.refetch()} />;
  return (
    <PageFrame title="New paper" narrow>
      {enabledModels(providers.data).length === 0 ? (
        <div className="panel p-6">
          <h2 className="text-lg">Add a model first</h2>
          <p className="mt-2">
            A paper is written by the models you connect, and none is set up or switched on yet.
          </p>
          <p className="mt-4"><Link to="/app/settings/models" className="btn btn-primary">Open model settings</Link></p>
        </div>
      ) : <NewPaperForm providers={providers.data} />}
    </PageFrame>
  );
}
