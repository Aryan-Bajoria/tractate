import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiError, api, errorMessage, parseError, urls } from "./api";

const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });

afterEach(() => vi.unstubAllGlobals());

describe("parseError", () => {
  it("reads the documented error body", async () => {
    const e = await parseError(json(409, { error: { code: "stale", message: "The paper has changed." } }));
    expect(e).toBeInstanceOf(ApiError);
    expect(e).toMatchObject({ status: 409, code: "stale", message: "The paper has changed." });
  });

  it("falls back to the status when the body is not JSON", async () => {
    const e = await parseError(new Response("<html>Bad gateway</html>", { status: 503 }));
    expect(e).toMatchObject({ status: 503, code: "unavailable" });
    expect(e.message).not.toMatch(/html/);
  });

  it("falls back when the JSON has another shape", async () => {
    expect(await parseError(json(404, { detail: "nope" }))).toMatchObject({ status: 404, code: "not_found" });
    expect(await parseError(json(400, { error: "flat string" }))).toMatchObject({ code: "bad_request" });
    expect(await parseError(json(400, { error: { code: 5, message: null } }))).toMatchObject({ code: "bad_request" });
  });

  it("treats an unknown status as an internal error", async () => {
    expect(await parseError(new Response(null, { status: 418 }))).toMatchObject({ status: 418, code: "internal" });
  });
});

describe("api client", () => {
  it("sends JSON with same-origin credentials and returns the parsed body", async () => {
    const fetchMock = vi.fn(async () => json(200, { id: "u1", email: "a@b.co" }));
    vi.stubGlobal("fetch", fetchMock);
    const user = await api.login({ email: "a@b.co", password: "long-password" });
    expect(user).toMatchObject({ id: "u1" });
    expect(fetchMock).toHaveBeenCalledWith("/api/auth/login", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ email: "a@b.co", password: "long-password" }),
    });
  });

  it("records agreement to changed terms and returns the user", async () => {
    const fetchMock = vi.fn(async (_url: string, _init: RequestInit) => json(200, { id: "u1", must_accept: [] }));
    vi.stubGlobal("fetch", fetchMock);
    expect(await api.acceptTerms()).toMatchObject({ must_accept: [] });
    expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/me/accept");
    expect(fetchMock.mock.calls[0]?.[1]).toMatchObject({ method: "POST", body: JSON.stringify({ accept_terms: true }) });
  });

  it("sends the head's seq and rev with a save, so a stale tab is refused", async () => {
    const fetchMock = vi.fn(async (_url: string, _init: RequestInit) => json(200, { seq: 5, rev: 3 }));
    vi.stubGlobal("fetch", fetchMock);
    await api.saveVersion("p1", { tex: "x", bib: "", base_seq: 5, base_rev: 2 });
    expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/papers/p1/versions");
    expect(JSON.parse(String(fetchMock.mock.calls[0]?.[1].body))).toEqual({ tex: "x", bib: "", base_seq: 5, base_rev: 2 });
  });

  it("sends no body or content type on GET", async () => {
    const fetchMock = vi.fn(async () => json(200, []));
    vi.stubGlobal("fetch", fetchMock);
    await api.papers();
    expect(fetchMock).toHaveBeenCalledWith("/api/papers", { method: "GET", credentials: "same-origin", headers: undefined, body: undefined });
  });

  it("resolves to undefined on 204", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response(null, { status: 204 })));
    await expect(api.deletePaper("p1")).resolves.toBeUndefined();
  });

  it("throws a typed error for a non-2xx response", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => json(401, { error: { code: "unauthorized", message: "Sign in to continue." } })));
    await expect(api.me()).rejects.toMatchObject({ name: "ApiError", status: 401, code: "unauthorized" });
  });

  it("turns a network failure into a typed error with a readable message", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => { throw new TypeError("Failed to fetch"); }));
    const error = await api.config().catch((e: unknown) => e);
    expect(error).toMatchObject({ status: 0, code: "network" });
    expect(errorMessage(error)).toMatch(/Could not reach the server/);
  });

  it("escapes ids and builds the documented URLs", async () => {
    const fetchMock = vi.fn(async (_url: string) => json(200, {}));
    vi.stubGlobal("fetch", fetchMock);
    await api.diff("a/b", 3, 7);
    expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/papers/a%2Fb/diff?from=3&to=7");
    expect(urls.pdf("p1", 4)).toBe("/api/papers/p1/pdf?seq=4");
    expect(urls.exportPaper("p1", "docx")).toBe("/api/papers/p1/export?format=docx");
    expect(urls.events("p1", 0)).toBe("/api/papers/p1/events");
    expect(urls.events("p1", 42)).toBe("/api/papers/p1/events?after=42");
  });
});
