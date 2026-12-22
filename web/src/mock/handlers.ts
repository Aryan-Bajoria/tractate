import type {
  CompileError, CompileResult, Effort, ModelEntry, Provider, ProviderKind, ProviderTest, Run, RunRequest, User, Version, VersionFull,
} from "../lib/types";
import {
  HttpError, commit, countWords, db, detail, emit, head, nextId, notFound, now, save, touch,
  type MockPaper, type MockUser,
} from "./db";
import { LEGAL, PRESETS, flag, mockConfig, template } from "./fixtures";
import { play, stop } from "./run";
import { wordDiff } from "./diff";

type Body = Record<string, unknown>;
interface Ctx {
  params: string[];
  body: Body;
  query: URLSearchParams;
}
type Handler = (ctx: Ctx, user: MockUser) => unknown;

const routes: { method: string; pattern: RegExp; handler: Handler; open: boolean }[] = [];
const route = (open: boolean) => (method: string, path: string, handler: Handler) => {
  const pattern = new RegExp(`^${path.replace(/:[a-z]+/g, "([^/]+)")}$`);
  routes.push({ method, pattern, handler, open });
};
const open = route(true);
const authed = route(false);

const bad = (message: string) => new HttpError(400, "bad_request", message);
const text = (v: unknown) => (typeof v === "string" ? v : "");
const publicUser = ({ password: _password, ...user }: MockUser): User => ({
  ...user,
  must_accept: flag("must-accept") ? ["terms", "privacy"] : [],
});

function paperOf(id: string | undefined, user: MockUser): MockPaper {
  const p = db.papers.find((x) => x.summary.id === id && x.user === user.id);
  if (!p) throw notFound();
  return p;
}

function providerOf(id: string | undefined, user: MockUser): Provider & { user: string } {
  const p = db.providers.find((x) => x.id === id && x.user === user.id);
  if (!p) throw notFound();
  return p;
}

function modelOf(id: string | undefined, user: MockUser): { provider: Provider; model: ModelEntry } {
  for (const provider of db.providers.filter((p) => p.user === user.id)) {
    const model = provider.models.find((m) => m.id === id);
    if (model) return { provider, model };
  }
  throw notFound();
}

const listed = ({ tex: _tex, bib: _bib, spans: _spans, ...v }: VersionFull): Version => v;

open("GET", "/api/config", () => mockConfig());
open("GET", "/api/legal", () => LEGAL.map(({ slug, title, version }) => ({ slug, title, version })));
open("GET", "/api/legal/:slug", ({ params }) => {
  const doc = LEGAL.find((d) => d.slug === params[0]);
  if (!doc) throw notFound();
  return doc;
});

open("POST", "/api/auth/register", ({ body }) => {
  const email = text(body.email).trim().toLowerCase();
  if (!mockConfig().signup_enabled) throw new HttpError(403, "forbidden", "Registration is closed on this server.");
  if (!/^\S+@\S+\.\S+$/.test(email)) throw bad("Enter a valid email address.");
  if (text(body.password).length < 10) throw bad("The password must be at least 10 characters.");
  if (body.accept_terms !== true || body.confirm_age !== true) {
    throw bad("You must accept the terms and confirm your age to register.");
  }
  if (db.users.some((u) => u.email === email)) {
    throw new HttpError(409, "conflict", "An account with that email already exists.");
  }
  const user: MockUser = {
    id: nextId("usr"), email, created_at: now(),
    marketing_opt_in: body.marketing_opt_in === true, password: text(body.password),
  };
  db.users.push(user);
  db.session = user.id;
  return publicUser(user);
});
open("POST", "/api/auth/login", ({ body }) => {
  const email = text(body.email).trim().toLowerCase();
  const user = db.users.find((u) => u.email === email && u.password === body.password);
  if (!user) throw new HttpError(401, "unauthorized", "That email and password do not match an account.");
  db.session = user.id;
  return publicUser(user);
});
open("POST", "/api/auth/logout", () => {
  db.session = null;
});
open("POST", "/api/unsubscribe", ({ body }) => {
  const token = text(body.token);
  const user = db.users.find((u) => u.id === token) ?? (token === "demo" ? db.users[0] : undefined);
  if (!user && token !== "demo") throw bad("This unsubscribe link is not valid or has expired.");
  if (user) user.marketing_opt_in = false;
  const [name, domain] = (user?.email ?? "ada@example.com").split("@");
  return { email_hint: `${(name ?? "").charAt(0)}…@${domain}` };
});

authed("GET", "/api/me", (_ctx, user) => publicUser(user));
authed("POST", "/api/me/accept", ({ body }, user) => {
  if (body.accept_terms !== true) throw bad("Accept the Terms of Service and the Privacy Policy to continue.");
  localStorage.removeItem("mock:must-accept");
  return publicUser(user);
});
authed("PATCH", "/api/me", ({ body }, user) => {
  if (typeof body.marketing_opt_in === "boolean") user.marketing_opt_in = body.marketing_opt_in;
  if (body.new_password !== undefined) {
    if (body.current_password !== user.password) throw new HttpError(403, "forbidden", "The current password is not correct.");
    if (text(body.new_password).length < 10) throw bad("The new password must be at least 10 characters.");
    user.password = text(body.new_password);
  }
  return publicUser(user);
});
authed("DELETE", "/api/me", ({ body }, user) => {
  if (body.password !== user.password) throw new HttpError(403, "forbidden", "The password is not correct.");
  db.papers.filter((p) => p.user === user.id).forEach((p) => p.playing && stop(p.playing.runId));
  db.users = db.users.filter((u) => u.id !== user.id);
  db.providers = db.providers.filter((p) => p.user !== user.id);
  db.papers = db.papers.filter((p) => p.user !== user.id);
  db.session = null;
});

authed("GET", "/api/provider-presets", () => PRESETS);
authed("GET", "/api/providers", (_ctx, user) => db.providers.filter((p) => p.user === user.id));
authed("POST", "/api/providers", ({ body }, user) => {
  const kind = text(body.kind) as ProviderKind;
  const name = text(body.name).trim() || (kind === "demo" ? "Offline demo" : "");
  if (!name) throw bad("Give the provider a name.");
  if (kind !== "demo" && !/^https?:\/\//.test(text(body.base_url))) throw bad("The base URL must start with http:// or https://.");
  const key = text(body.api_key);
  const provider: Provider & { user: string } = {
    id: nextId("prv"), user: user.id, name, kind, base_url: kind === "demo" ? "" : text(body.base_url),
    has_key: key !== "", key_hint: key ? key.slice(-4) : null,
    max_concurrency: Number(body.max_concurrency) || 4, models: [],
  };
  db.providers.push(provider);
  return provider;
});
authed("PATCH", "/api/providers/:id", ({ params, body }, user) => {
  const p = providerOf(params[0], user);
  if (typeof body.name === "string") p.name = body.name;
  if (typeof body.base_url === "string") p.base_url = body.base_url;
  if (typeof body.max_concurrency === "number") p.max_concurrency = body.max_concurrency;
  if (typeof body.api_key === "string" && body.api_key) {
    p.has_key = true;
    p.key_hint = body.api_key.slice(-4);
  }
  return p;
});
authed("DELETE", "/api/providers/:id", ({ params }, user) => {
  const p = providerOf(params[0], user);
  db.providers = db.providers.filter((x) => x !== p);
});
authed("POST", "/api/providers/:id/test", ({ params }, user): ProviderTest => {
  const p = providerOf(params[0], user);
  if (p.kind === "demo") return { ok: true, models: PRESETS.find((x) => x.kind === "demo")?.suggested_models ?? [], error: null };
  if (p.base_url.includes("unreachable")) {
    return { ok: false, models: [], error: "Connection refused. Check the base URL and that the server is running." };
  }
  const preset = PRESETS.find((x) => x.base_url === p.base_url);
  return { ok: true, models: preset?.suggested_models ?? ["mock-model-a", "mock-model-b"], error: null };
});
authed("POST", "/api/providers/:id/models", ({ params, body }, user) => {
  const p = providerOf(params[0], user);
  const model = text(body.model).trim();
  if (!model) throw bad("Enter a model id.");
  const entry: ModelEntry = {
    id: nextId("mdl"), provider_id: p.id, model, label: text(body.label).trim() || model,
    effort: (text(body.effort) || "default") as Effort, enabled: true,
  };
  p.models.push(entry);
  return entry;
});
authed("PATCH", "/api/models/:id", ({ params, body }, user) => {
  const { model } = modelOf(params[0], user);
  if (typeof body.label === "string" && body.label.trim()) model.label = body.label.trim();
  if (typeof body.effort === "string") model.effort = body.effort as Effort;
  if (typeof body.enabled === "boolean") model.enabled = body.enabled;
  return model;
});
authed("DELETE", "/api/models/:id", ({ params }, user) => {
  const { provider, model } = modelOf(params[0], user);
  provider.models = provider.models.filter((m) => m !== model);
});

authed("GET", "/api/papers", (_ctx, user) =>
  db.papers.filter((p) => p.user === user.id).map((p) => p.summary)
    .sort((a, b) => b.created_at.localeCompare(a.created_at)));
authed("POST", "/api/papers", ({ body }, user) => {
  const thesis = text(body.thesis).trim();
  if (!thesis) throw bad("Enter a thesis.");
  const title = text(body.title).trim() || thesis.split(/\s+/).slice(0, 8).join(" ").replace(/[.,;:]$/, "");
  const created = now();
  const tex = template(title);
  const p: MockPaper = {
    user: user.id,
    summary: { id: nextId("ppr"), title, thesis, status: "empty", created_at: created, updated_at: created, head_seq: 1, final_seq: null },
    authors: [{ idx: 0, kind: "system", label: "Template", model: null }],
    versions: [{
      seq: 1, rev: 0, author: 0, message: "Start from the template", kind: "template", run_id: null,
      created_at: created, words: countWords(tex), tex, bib: "", spans: [[0, tex.length]],
    }],
    sources: [], notes: [], runs: [], events: [], playing: null,
  };
  db.papers.push(p);
  return detail(p);
});
authed("GET", "/api/papers/:id", ({ params }, user) => detail(paperOf(params[0], user)));
authed("PATCH", "/api/papers/:id", ({ params, body }, user) => {
  const p = paperOf(params[0], user);
  if (!text(body.title).trim()) throw bad("The title cannot be empty.");
  p.summary = { ...p.summary, title: text(body.title).trim(), updated_at: now() };
  return p.summary;
});
authed("DELETE", "/api/papers/:id", ({ params }, user) => {
  const p = paperOf(params[0], user);
  if (p.playing) stop(p.playing.runId);
  db.papers = db.papers.filter((x) => x !== p);
});
authed("GET", "/api/papers/:id/versions", ({ params }, user) =>
  paperOf(params[0], user).versions.map(listed).reverse());
authed("GET", "/api/papers/:id/versions/:seq", ({ params }, user) => {
  const v = paperOf(params[0], user).versions.find((x) => x.seq === Number(params[1]));
  if (!v) throw notFound();
  return v;
});

function humanAuthor(p: MockPaper, user: MockUser): number {
  const found = p.authors.find((a) => a.kind === "human" && a.label === user.email);
  if (found) return found.idx;
  p.authors.push({ idx: p.authors.length, kind: "human", label: user.email, model: null });
  return p.authors.length - 1;
}

const busy = (p: MockPaper) => p.runs.some((r) => r.status === "running" || r.status === "queued");

authed("POST", "/api/papers/:id/versions", ({ params, body }, user) => {
  const p = paperOf(params[0], user);
  if (busy(p)) throw new HttpError(409, "conflict", "The paper cannot be edited while a run is active.");
  const h = head(p);
  if (body.base_seq !== h.seq || (typeof body.base_rev === "number" && body.base_rev !== h.rev)) {
    throw new HttpError(409, "stale", "The paper has changed since you loaded it.");
  }
  const author = humanAuthor(p, user);
  const change = { tex: text(body.tex), ...(typeof body.bib === "string" ? { bib: body.bib } : {}) };
  const message = text(body.message) || "Edit by hand";
  const recent = h.kind === "human" && h.author === author
    && Date.now() - new Date(h.created_at).getTime() < 10 * 60_000;
  const version = commit(p, author, "human", message, null, change);
  if (recent) {
    // A second save within ten minutes replaces the first: same seq, next rev.
    p.versions.splice(p.versions.length - 2, 1);
    version.seq = h.seq;
    version.rev = h.rev + 1;
    touch(p, h.seq);
  }
  if (p.summary.status === "empty") p.summary = { ...p.summary, status: "ready" };
  return version;
});
authed("POST", "/api/papers/:id/restore", ({ params, body }, user) => {
  const p = paperOf(params[0], user);
  if (busy(p)) throw new HttpError(409, "conflict", "A version cannot be restored while a run is active.");
  const old = p.versions.find((v) => v.seq === body.seq);
  if (!old) throw notFound();
  const version = commit(p, humanAuthor(p, user), "restore", `Restore version ${old.seq}`, null, { bib: old.bib });
  // Restored text keeps the attribution it had in the old version.
  Object.assign(version, { tex: old.tex, spans: old.spans, words: old.words });
  touch(p);
  return version;
});
authed("GET", "/api/papers/:id/diff", ({ params, query }, user) => {
  const p = paperOf(params[0], user);
  const from = p.versions.find((v) => v.seq === Number(query.get("from")));
  const to = p.versions.find((v) => v.seq === Number(query.get("to")));
  if (!from || !to) throw notFound();
  return { from: from.seq, to: to.seq, segments: wordDiff(from.tex, to.tex) };
});
authed("POST", "/api/papers/:id/compile", ({ params, body }, user): CompileResult => {
  const p = paperOf(params[0], user);
  const v = typeof body.seq === "number" ? p.versions.find((x) => x.seq === body.seq) : head(p);
  if (!v) throw notFound();
  const errors: CompileError[] = v.tex.split("\n").flatMap((line, i) =>
    line.includes("\\undefinedcommand") ? [{ line: i + 1, message: "Undefined control sequence \\undefinedcommand." }] : []);
  if (!/\\end\{document\}/.test(v.tex)) errors.push({ line: null, message: "Missing \\end{document}." });
  return {
    ok: errors.length === 0, seq: v.seq, errors,
    log: errors.length ? "! Undefined control sequence.\nNo PDF was written." : "Output written (mock).", ms: 420,
  };
});
authed("GET", "/api/papers/:id/sources", ({ params }, user) => paperOf(params[0], user).sources);
authed("GET", "/api/papers/:id/notes", ({ params }, user) => paperOf(params[0], user).notes);
authed("GET", "/api/papers/:id/runs", ({ params }, user) => paperOf(params[0], user).runs.slice().reverse());
authed("POST", "/api/papers/:id/runs", ({ params, body }, user) => {
  const p = paperOf(params[0], user);
  if (busy(p)) throw new HttpError(409, "conflict", "A run is already active for this paper.");
  const config = body as unknown as RunRequest;
  if (!Array.isArray(config.models) || config.models.length === 0) throw bad("Choose at least one model.");
  const run: Run = {
    id: nextId("run"), paper_id: p.summary.id, kind: config.kind, status: "queued", phase: null, error: null,
    config, usage: { input_tokens: 0, output_tokens: 0 }, created_at: now(), started_at: null, finished_at: null,
  };
  p.runs.push(run);
  p.summary = { ...p.summary, status: "running" };
  play(p, run);
  return run;
});
authed("POST", "/api/runs/:id/cancel", ({ params }, user) => {
  const p = db.papers.find((x) => x.user === user.id && x.runs.some((r) => r.id === params[0]));
  const run = p?.runs.find((r) => r.id === params[0]);
  if (!p || !run) throw notFound();
  if (run.status === "running" || run.status === "queued") {
    stop(run.id);
    p.playing = null;
    run.status = "cancelled";
    run.phase = null;
    run.finished_at = now();
    p.summary = { ...p.summary, status: p.versions.length > 1 ? "ready" : "empty" };
    emit(p, run.id, "run.cancelled", null, {});
  }
  return run;
});

/** Answers one request the way the server would: a status and a JSON body, or 204. */
export function handle(method: string, url: URL, body: Body): { status: number; body?: unknown } {
  try {
    for (const r of routes) {
      const m = r.method === method ? r.pattern.exec(url.pathname) : null;
      if (!m) continue;
      const user = db.users.find((u) => u.id === db.session);
      if (!r.open && !user) throw new HttpError(401, "unauthorized", "Sign in to continue.");
      const result = r.handler({ params: m.slice(1).map(decodeURIComponent), body, query: url.searchParams }, user as MockUser);
      save();
      return result === undefined ? { status: 204 } : { status: 200, body: result };
    }
    throw notFound();
  } catch (e) {
    if (!(e instanceof HttpError)) throw e;
    return { status: e.status, body: { error: { code: e.code, message: e.message } } };
  }
}
