import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { keys } from "../lib/queries";
import type { NoticeName } from "../lib/types";
import { Loading, Problem } from "../components/ui";
import { usePageTitle } from "../lib/pageTitle";

/** A page about the software itself, written in Markdown on the server. */
export function Notice({ name }: { name: NoticeName }) {
  const notice = useQuery({ queryKey: keys.notice(name), queryFn: () => api.notice(name), staleTime: Infinity });
  usePageTitle(notice.data?.title ?? "About");
  if (notice.isPending) return <Loading label="Loading" />;
  if (notice.isError) return <Problem error={notice.error} onRetry={() => void notice.refetch()} />;
  return (
    <article className="mx-auto w-full max-w-[46rem] px-4 pt-10 sm:px-6">
      <h1 className="mb-4 text-[1.6rem]">{notice.data.title}</h1>
      <div className="prose" dangerouslySetInnerHTML={{ __html: notice.data.html }} />
    </article>
  );
}
