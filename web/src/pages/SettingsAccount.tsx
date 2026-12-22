import { useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, urls } from "../lib/api";
import { changedDocuments } from "../lib/labels";
import { keys, useSession } from "../lib/queries";
import type { User } from "../lib/types";
import { Check, ConfirmDialog, ErrorNote, Field } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";
import { PageFrame } from "../components/PageFrame";

const MIN_PASSWORD = 10;

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="grid gap-3 border-t border-rule py-6">
      <h2 className="text-lg">{title}</h2>
      {children}
    </section>
  );
}

function ChangePassword() {
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const change = useMutation({
    mutationFn: () => api.updateMe({ current_password: current, new_password: next }),
    onSuccess: () => {
      setCurrent("");
      setNext("");
    },
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    change.mutate();
  };
  return (
    <form onSubmit={submit} className="grid max-w-sm gap-4">
      <Field label="Current password" type="password" autoComplete="current-password" required value={current} onChange={(e) => setCurrent(e.target.value)} />
      <Field label="New password" type="password" autoComplete="new-password" required minLength={MIN_PASSWORD} hint={`At least ${MIN_PASSWORD} characters.`} value={next} onChange={(e) => setNext(e.target.value)} />
      <div aria-live="polite">
        <ErrorNote error={change.error} />
        {change.isSuccess && <p className="note note-good">Password changed.</p>}
      </div>
      <div><button type="submit" className="btn" disabled={change.isPending}>{change.isPending ? "Changing…" : "Change password"}</button></div>
    </form>
  );
}

function Marketing({ user }: { user: User }) {
  const client = useQueryClient();
  const update = useMutation({
    mutationFn: (on: boolean) => api.updateMe({ marketing_opt_in: on }),
    onSuccess: (me) => client.setQueryData(keys.me, me),
  });
  return (
    <div className="grid gap-2">
      <Check checked={update.isPending ? update.variables : user.marketing_opt_in} disabled={update.isPending} onChange={(e) => update.mutate(e.target.checked)} hint="Occasional news about the product. Off unless you turn it on.">
        Email me product updates
      </Check>
      <div aria-live="polite">
        <ErrorNote error={update.error} />
        {update.isPending && <p className="text-sm text-ink-2">Saving…</p>}
        {update.isSuccess && <p className="text-sm text-ok">Saved. Product-update emails are {user.marketing_opt_in ? "on" : "off"}.</p>}
      </div>
    </div>
  );
}

function DeleteAccount() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const [password, setPassword] = useState("");
  const [confirming, setConfirming] = useState(false);
  const remove = useMutation({
    mutationFn: () => api.deleteMe(password),
    onSuccess: () => {
      client.clear();
      void navigate("/login", { replace: true });
    },
  });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    remove.reset();
    setConfirming(true);
  };
  return (
    <>
      <form onSubmit={submit} className="grid gap-4">
        <p className="max-w-prose">
          Deleting your account deletes it and everything in it from the live database now: papers, version history, providers and
          stored API keys. It cannot be undone. The <Link to="/legal/privacy">Privacy Policy</Link> says how long backup copies last.
        </p>
        <div className="max-w-sm">
          <Field label="Password" type="password" autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} />
        </div>
        <div><button type="submit" className="btn btn-danger">Delete account</button></div>
      </form>
      <ConfirmDialog
        open={confirming}
        title="Delete your account?"
        confirmLabel={remove.isPending ? "Deleting…" : "Delete account"}
        cancelLabel="Keep account"
        danger
        busy={remove.isPending}
        error={remove.error}
        onConfirm={() => remove.mutate()}
        onClose={() => setConfirming(false)}
      >
        <p>Your papers, their version history, your providers and stored API keys will be deleted now. This cannot be undone.</p>
      </ConfirmDialog>
    </>
  );
}

export function SettingsAccount() {
  usePageTitle("Account");
  const session = useSession();
  if (session.status !== "in") return null;
  const changed = changedDocuments(session.user.must_accept);
  return (
    <PageFrame title="Account" narrow>
      {changed.length > 0 && (
        <p className="note note-warn mb-6">
          The {changed.map((doc) => doc.title).join(" and the ")} changed and you have not agreed to the new version.
          Until you do, you can export your data or delete your account here. <Link to="/app">Read and agree</Link>
        </p>
      )}
      <dl className="pb-6">
        <dt className="text-sm text-ink-2">Email</dt>
        <dd className="[overflow-wrap:anywhere]">{session.user.email}</dd>
      </dl>
      <Section title="Password"><ChangePassword /></Section>
      <Section title="Emails"><Marketing user={session.user} /></Section>
      <Section title="Your data">
        <p className="max-w-prose">Download your account data and content as one JSON file. It leaves out your password, session tokens and API keys, apart from each key’s last four characters.</p>
        <div><a className="btn" href={urls.accountExport} download>Export my data</a></div>
      </Section>
      <Section title="Delete account"><DeleteAccount /></Section>
    </PageFrame>
  );
}
