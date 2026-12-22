import { Fragment, useEffect, useId, useRef, useState, type FormEvent } from "react";
import { Link } from "react-router";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { joinList } from "../lib/format";
import { changedDocuments } from "../lib/labels";
import { keys, useSignOut } from "../lib/queries";
import type { AcceptedDocument } from "../lib/types";
import { Check, ErrorNote } from "./ui";

/** The one signed-in screen that stays open without agreeing: it holds the data export and account deletion. */
export const ACCOUNT_PATH = "/app/settings/account";

/** Shown over every other signed-in screen until the person agrees to the changed documents or signs out. */
export function AcceptUpdates({ documents }: { documents: AcceptedDocument[] }) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const client = useQueryClient();
  const [agreed, setAgreed] = useState(false);
  const [tried, setTried] = useState(false);
  const signOut = useSignOut();
  const accept = useMutation({
    mutationFn: api.acceptTerms,
    onSuccess: (user) => client.setQueryData(keys.me, user),
  });
  const reopen = () => {
    if (ref.current && !ref.current.open) ref.current.showModal();
  };
  useEffect(() => {
    reopen();
    // Once the dialog is gone the page is no longer inert; start the person at its content.
    return () => document.getElementById("main")?.focus({ preventScroll: true });
  }, []);

  const changed = changedDocuments(documents);
  const titles = joinList(changed.map((doc) => doc.title));
  const singular = changed.length === 1 && changed[0]?.slug === "privacy";
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setTried(true);
    if (agreed) accept.mutate();
  };
  return (
    // Escape must not dismiss this one; a browser that closes it anyway gets it straight back.
    <dialog ref={ref} className="dialog" aria-labelledby={titleId} onCancel={(e) => e.preventDefault()} onClose={reopen}>
      <form onSubmit={submit} className="grid gap-4 p-5">
        <h2 id={titleId} className="text-lg">{titles} updated</h2>
        <p>
          {changed.map((doc, i) => (
            <Fragment key={doc.slug}>
              {i === 0 ? "The " : " and the "}
              <Link to={`/legal/${doc.slug}`} target="_blank">{doc.title}</Link>
            </Fragment>
          ))}
          {singular ? " has changed since you last agreed to it. Read it" : " have changed since you last agreed to them. Read them"}
          {" "}before you continue. <span className="text-sm text-ink-2">The links open in a new tab.</span>
        </p>
        <Check checked={agreed} onChange={(e) => setAgreed(e.target.checked)} aria-invalid={tried && !agreed ? true : undefined}>
          I agree to the updated {titles}
        </Check>
        {tried && !agreed && (
          <p role="alert" className="text-sm font-[560] text-danger">Tick the box to continue, or sign out.</p>
        )}
        <ErrorNote error={accept.error ?? signOut.error} />
        <div className="flex flex-wrap gap-3">
          <button type="submit" className="btn btn-primary" disabled={accept.isPending}>
            {accept.isPending ? "Saving…" : "Continue"}
          </button>
          <button type="button" className="btn" disabled={signOut.isPending} onClick={() => signOut.mutate()}>
            Sign out
          </button>
        </div>
        <p><Link to={ACCOUNT_PATH}>Export or delete my account instead</Link></p>
      </form>
    </dialog>
  );
}
