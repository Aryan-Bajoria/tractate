import type {
  AppConfig, CompileResult, Diff, Effort, Id, LegalDoc, LegalDocSummary, ModelEntry, Note,
  PaperDetail, PaperSummary, Provider, ProviderKind, ProviderPreset, ProviderTest,
  RegisterRequest, Run, RunRequest, SaveVersionRequest, Source, User, Version, VersionFull,
} from "./types";

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
  }
}

const FALLBACK: Record<number, [code: string, message: string]> = {
  400: ["bad_request", "The server did not accept that request."],
  401: ["unauthorized", "Sign in to continue."],
  403: ["forbidden", "You are not allowed to do that."],
  404: ["not_found", "That could not be found."],
  409: ["conflict", "That conflicts with the current state. Reload and try again."],
  422: ["unprocessable", "The server could not process that."],
  429: ["rate_limited", "Too many requests. Wait a moment and try again."],
  503: ["unavailable", "The server is unavailable right now. Try again shortly."],
};

function isErrorBody(body: unknown): body is { error: { code: string; message: string } } {
  if (typeof body !== "object" || body === null || !("error" in body)) return false;
  const e = (body as { error: unknown }).error;
  return typeof e === "object" && e !== null
    && typeof (e as Record<string, unknown>).code === "string"
    && typeof (e as Record<string, unknown>).message === "string";
}

/** Turns any non-2xx response into an ApiError, whether or not the body is the documented shape. */
export async function parseError(res: Response): Promise<ApiError> {
  const body: unknown = await res.json().catch(() => null);
  if (isErrorBody(body)) return new ApiError(res.status, body.error.code, body.error.message);
  const [code, message] = FALLBACK[res.status] ?? ["internal", "Something went wrong on the server."];
  return new ApiError(res.status, code, message);
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : "Something went wrong.";
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  let res: Response;
  try {
    res = await fetch(path, {
      method,
      credentials: "same-origin",
      headers: body === undefined ? undefined : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, "network", "Could not reach the server. Check your connection and try again.");
  }
  if (!res.ok) throw await parseError(res);
  return (res.status === 204 ? undefined : await res.json()) as T;
}

const get = <T>(path: string) => request<T>("GET", path);
const post = <T>(path: string, body?: unknown) => request<T>("POST", path, body);
const patch = <T>(path: string, body: unknown) => request<T>("PATCH", path, body);
const del = (path: string, body?: unknown) => request<undefined>("DELETE", path, body);

const paper = (id: Id) => `/api/papers/${encodeURIComponent(id)}`;

export const api = {
  config: () => get<AppConfig>("/api/config"),
  legal: () => get<LegalDocSummary[]>("/api/legal"),
  legalDoc: (slug: string) => get<LegalDoc>(`/api/legal/${encodeURIComponent(slug)}`),
  register: (body: RegisterRequest) => post<User>("/api/auth/register", body),
  login: (body: { email: string; password: string }) => post<User>("/api/auth/login", body),
  logout: () => post<undefined>("/api/auth/logout"),
  unsubscribe: (token: string) => post<{ email_hint: string }>("/api/unsubscribe", { token }),

  me: () => get<User>("/api/me"),
  acceptTerms: () => post<User>("/api/me/accept", { accept_terms: true }),
  updateMe: (body: { marketing_opt_in: boolean } | { current_password: string; new_password: string }) =>
    patch<User>("/api/me", body),
  deleteMe: (password: string) => del("/api/me", { password }),

  presets: () => get<ProviderPreset[]>("/api/provider-presets"),
  providers: () => get<Provider[]>("/api/providers"),
  createProvider: (body: {
    name: string; kind: ProviderKind; base_url: string; api_key?: string; max_concurrency?: number;
  }) => post<Provider>("/api/providers", body),
  updateProvider: (id: Id, body: Partial<{
    name: string; base_url: string; api_key: string; max_concurrency: number;
  }>) => patch<Provider>(`/api/providers/${encodeURIComponent(id)}`, body),
  deleteProvider: (id: Id) => del(`/api/providers/${encodeURIComponent(id)}`),
  testProvider: (id: Id) => post<ProviderTest>(`/api/providers/${encodeURIComponent(id)}/test`),
  addModel: (providerId: Id, body: { model: string; label?: string; effort?: Effort }) =>
    post<ModelEntry>(`/api/providers/${encodeURIComponent(providerId)}/models`, body),
  updateModel: (id: Id, body: Partial<{ label: string; effort: Effort; enabled: boolean }>) =>
    patch<ModelEntry>(`/api/models/${encodeURIComponent(id)}`, body),
  deleteModel: (id: Id) => del(`/api/models/${encodeURIComponent(id)}`),

  papers: () => get<PaperSummary[]>("/api/papers"),
  createPaper: (body: { thesis: string; title?: string }) => post<PaperDetail>("/api/papers", body),
  paper: (id: Id) => get<PaperDetail>(paper(id)),
  renamePaper: (id: Id, title: string) => patch<PaperSummary>(paper(id), { title }),
  deletePaper: (id: Id) => del(paper(id)),
  versions: (id: Id) => get<Version[]>(`${paper(id)}/versions`),
  version: (id: Id, seq: number) => get<VersionFull>(`${paper(id)}/versions/${seq}`),
  saveVersion: (id: Id, body: SaveVersionRequest) => post<VersionFull>(`${paper(id)}/versions`, body),
  restore: (id: Id, seq: number) => post<VersionFull>(`${paper(id)}/restore`, { seq }),
  diff: (id: Id, from: number, to: number) => get<Diff>(`${paper(id)}/diff?from=${from}&to=${to}`),
  compile: (id: Id, seq?: number) => post<CompileResult>(`${paper(id)}/compile`, { seq }),
  sources: (id: Id) => get<Source[]>(`${paper(id)}/sources`),
  notes: (id: Id) => get<Note[]>(`${paper(id)}/notes`),
  runs: (id: Id) => get<Run[]>(`${paper(id)}/runs`),
  startRun: (id: Id, body: RunRequest) => post<Run>(`${paper(id)}/runs`, body),
  cancelRun: (runId: Id) => post<Run>(`/api/runs/${encodeURIComponent(runId)}/cancel`),
};

export const urls = {
  pdf: (id: Id, seq: number) => `${paper(id)}/pdf?seq=${seq}`,
  exportPaper: (id: Id, format: string) => `${paper(id)}/export?format=${encodeURIComponent(format)}`,
  events: (id: Id, after: number) => `${paper(id)}/events${after > 0 ? `?after=${after}` : ""}`,
  accountExport: "/api/me/export",
};
