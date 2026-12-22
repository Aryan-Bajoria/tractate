import { useSearchParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api, errorMessage } from "../lib/api";
import { usePageTitle } from "../lib/pageTitle";

export function Unsubscribe() {
  usePageTitle("Unsubscribe");
  const token = useSearchParams()[0].get("token") ?? "";
  // A query, not an effect, so the request is sent once even when React mounts twice in development.
  const result = useQuery({
    queryKey: ["unsubscribe", token],
    queryFn: () => api.unsubscribe(token),
    enabled: token !== "",
    retry: false,
    staleTime: Infinity,
    gcTime: Infinity,
  });
  return (
    <div className="mx-auto w-full max-w-xl px-4 pt-16" aria-live="polite">
      <h1 className="text-2xl">Unsubscribe</h1>
      <div className="mt-4">
        {token === "" ? (
          <p className="note note-bad">This link has no unsubscribe token. Open the link from the email again.</p>
        ) : result.isPending ? (
          <p>Unsubscribing…</p>
        ) : result.isError ? (
          <p className="note note-bad">{errorMessage(result.error)}</p>
        ) : (
          <p className="note note-good">
            You will no longer receive product-update emails at {result.data.email_hint}.
          </p>
        )}
      </div>
    </div>
  );
}
