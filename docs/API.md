# HTTP API

All routes are under `/api`. Bodies are JSON. Shapes are defined in `web/src/lib/types.ts` and mirrored in `server/src/models.rs`.

## Conventions

- **Auth**: an `HttpOnly`, `SameSite=Lax` session cookie named `sid`, set by register and login. Routes marked 🔒 return `401 unauthorized` without it.
- **Errors**: any non-2xx response is `{"error": {"code": "...", "message": "..."}}`. `message` is safe to show to the person.
  Codes: `bad_request` 400, `unauthorized` 401, `forbidden` 403, `not_found` 404, `conflict` 409, `stale` 409, `unprocessable` 422, `rate_limited` 429, `unavailable` 503, `internal` 500.
- **CSRF**: a non-GET request whose `Origin` header names another host is rejected with `403`.
- **Ownership**: every resource belongs to one user. Another user's id answers `404`.
- Timestamps are RFC 3339 UTC strings. Ids are opaque strings.

## Public

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/api/config` | | `AppConfig` |
| GET | `/api/legal` | | `LegalDocSummary[]` |
| GET | `/api/legal/{slug}` | | `LegalDoc` |
| POST | `/api/auth/register` | `RegisterRequest` | `User` (sets cookie). `accept_terms` and `confirm_age` must be `true`. |
| POST | `/api/auth/login` | `{email, password}` | `User` (sets cookie) |
| POST | `/api/auth/logout` | | `204` |
| POST | `/api/unsubscribe` | `{token}`, or `?token=` in the query | `{email_hint}`. Turns marketing email off. No sign-in needed. The query form is what mail clients use for one-click unsubscribe. |
| GET | `/health` | | `{"status":"ok"}` |

Legal slugs: `terms`, `privacy`, `cookies`, `refunds`, `acceptable-use`, `copyright`, `subprocessors`, `dpa`, `ai-disclosure`, `licenses`.

## Account 🔒

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/api/me` | | `User` |
| PATCH | `/api/me` | `{marketing_opt_in?: boolean}` or `{current_password, new_password}` | `User` |
| GET | `/api/me/export` | | A JSON file (`Content-Disposition: attachment`) with everything stored about the account. API keys are excluded. |
| DELETE | `/api/me` | `{password}` | `204`. Deletes the account and all of its data immediately. |

## Providers and models 🔒

| Method | Path | Body | Returns |
|---|---|---|---|
| GET | `/api/provider-presets` | | `ProviderPreset[]` |
| GET | `/api/providers` | | `Provider[]` |
| POST | `/api/providers` | `{name, kind, base_url, api_key?, max_concurrency?}` | `Provider` |
| PATCH | `/api/providers/{id}` | any of `{name, base_url, api_key, max_concurrency}` | `Provider` |
| DELETE | `/api/providers/{id}` | | `204` |
| POST | `/api/providers/{id}/test` | | `ProviderTest` (always 200; failure is `ok: false`) |
| POST | `/api/providers/{id}/models` | `{model, label?, effort?}` | `ModelEntry` |
| PATCH | `/api/models/{id}` | any of `{label, effort, enabled}` | `ModelEntry` |
| DELETE | `/api/models/{id}` | | `204` |

`kind: "demo"` needs no key or URL and produces placeholder text, so the flow can be tried offline.

## Papers 🔒

| Method | Path | Body / query | Returns |
|---|---|---|---|
| GET | `/api/papers` | | `PaperSummary[]`, newest first |
| POST | `/api/papers` | `{thesis, title?}` | `PaperDetail` |
| GET | `/api/papers/{id}` | | `PaperDetail` |
| PATCH | `/api/papers/{id}` | `{title}` | `PaperSummary` |
| DELETE | `/api/papers/{id}` | | `204` |
| GET | `/api/papers/{id}/versions` | | `Version[]`, newest first |
| GET | `/api/papers/{id}/versions/{seq}` | | `VersionFull` |
| POST | `/api/papers/{id}/versions` | `SaveVersionRequest` | `VersionFull`. `409 stale` if `base_seq` is not the head; `409 conflict` while a run is active. |
| POST | `/api/papers/{id}/restore` | `{seq}` | `VersionFull` (a new version with the old content) |
| GET | `/api/papers/{id}/diff` | `?from=&to=` | `Diff` (word level) |
| POST | `/api/papers/{id}/compile` | `{seq?}` | `CompileResult` (always 200; failure is `ok: false`) |
| GET | `/api/papers/{id}/pdf` | `?seq=` | `application/pdf`, or `422 unprocessable` if it does not compile |
| GET | `/api/papers/{id}/export` | `?format=&seq=` | The file, as an attachment |
| GET | `/api/papers/{id}/sources` | | `Source[]` |
| GET | `/api/papers/{id}/notes` | | `Note[]`, oldest first |
| GET | `/api/papers/{id}/runs` | | `Run[]`, newest first |
| POST | `/api/papers/{id}/runs` | `RunRequest` | `Run`. `409 conflict` if a run is already active. |
| POST | `/api/runs/{id}/cancel` | | `Run` |
| GET | `/api/papers/{id}/events` | `?after=<event id>` | Server-sent events, below |

A human save by the same person within ten minutes of their previous save replaces that version instead of adding one, so typing does not flood the history. `seq` stays the same in that case.

## Events

`GET /api/papers/{id}/events` is a `text/event-stream`. Each message is

```
id: 4182
data: {"id":4182,"run_id":"…","ts":"…","kind":"version.committed","author":3,"data":{"seq":12,"message":"Draft Methods"}}
```

Events are stored, so the stream first replays everything after `after` (or after the `Last-Event-ID` header on reconnect) and then stays open. A comment line is sent every 15 seconds to keep the connection alive. Event kinds and their `data` are listed beside `RunEvent` in `types.ts`.

## Attribution

`VersionFull.spans` says who wrote each part of `tex`: `[[author_idx, length], …]`, lengths in UTF-16 code units (JavaScript string indices), covering the whole string in order. `author_idx` indexes `PaperDetail.authors`. Text carries the author who last inserted or changed it; text that survives an edit keeps its earlier author.
