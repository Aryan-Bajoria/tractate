import { useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { keys } from "../lib/queries";
import { Loading, Problem } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";

export function Legal() {
  const { slug = "" } = useParams();
  const doc = useQuery({ queryKey: keys.legalDoc(slug), queryFn: () => api.legalDoc(slug), staleTime: Infinity });
  usePageTitle(doc.data?.title ?? "Legal");
  if (doc.isPending) return <Loading label="Loading" />;
  if (doc.isError) return <Problem error={doc.error} onRetry={() => void doc.refetch()} />;
  // The operator's Markdown usually opens with its own title; only add one when it does not.
  const hasHeading = /^\s*<h1[\s>]/i.test(doc.data.html);
  return (
    <article className="mx-auto w-full max-w-[46rem] px-4 pt-10 sm:px-6">
      {!hasHeading && <h1 className="mb-4 text-[1.6rem]">{doc.data.title}</h1>}
      <div className="prose" dangerouslySetInnerHTML={{ __html: doc.data.html }} />
      <p className="mt-8 text-sm text-ink-2">Document version {doc.data.version}</p>
    </article>
  );
}
