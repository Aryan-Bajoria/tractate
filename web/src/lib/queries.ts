import { QueryCache, QueryClient, MutationCache, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { ApiError, api } from "./api";
import { FALLBACK_BRAND } from "./brand";
import type { Id, User } from "./types";

export const keys = {
  config: ["config"] as const,
  me: ["me"] as const,
  legal: ["legal"] as const,
  legalDoc: (slug: string) => ["legal", slug] as const,
  presets: ["provider-presets"] as const,
  providers: ["providers"] as const,
  papers: ["papers"] as const,
  paper: (id: Id) => ["paper", id] as const,
  versions: (id: Id) => ["paper", id, "versions"] as const,
  version: (id: Id, seq: number) => ["paper", id, "version", seq] as const,
  diff: (id: Id, from: number, to: number) => ["paper", id, "diff", from, to] as const,
  sources: (id: Id) => ["paper", id, "sources"] as const,
  notes: (id: Id) => ["paper", id, "notes"] as const,
  runs: (id: Id) => ["paper", id, "runs"] as const,
};

const isStatus = (error: unknown, status: number) => error instanceof ApiError && error.status === status;

export function createQueryClient(): QueryClient {
  // A 401 anywhere means the session ended; re-checking /api/me sends the person to the login page.
  const onError = (error: unknown) => {
    if (isStatus(error, 401)) void client.invalidateQueries({ queryKey: keys.me });
  };
  const client: QueryClient = new QueryClient({
    queryCache: new QueryCache({ onError: (error, query) => { if (query.queryKey[0] !== "me") onError(error); } }),
    mutationCache: new MutationCache({ onError }),
    defaultOptions: {
      queries: {
        staleTime: 5_000,
        retry: (failures, error) =>
          failures < 2 && error instanceof ApiError && (error.status === 0 || error.status >= 500),
      },
    },
  });
  return client;
}

export const useConfig = () => useQuery({ queryKey: keys.config, queryFn: api.config, staleTime: Infinity });

export const useBrand = (): string => useConfig().data?.brand || FALLBACK_BRAND;

export type Session =
  | { status: "loading" }
  | { status: "in"; user: User }
  | { status: "out" }
  | { status: "error"; error: Error; retry: () => void };

export function useSession(): Session {
  const me = useQuery({ queryKey: keys.me, queryFn: api.me, staleTime: 60_000, retry: false });
  if (me.data) return { status: "in", user: me.data };
  if (me.isPending) return { status: "loading" };
  if (isStatus(me.error, 401)) return { status: "out" };
  return { status: "error", error: me.error ?? new Error("Unknown error"), retry: () => void me.refetch() };
}

/** Ends the session, forgets everything loaded for it and shows the login page. */
export function useSignOut() {
  const client = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: api.logout,
    onSuccess: () => {
      client.clear();
      void navigate("/login");
    },
  });
}

export const useProviders = () => useQuery({ queryKey: keys.providers, queryFn: api.providers });
