# Tractate

Type in a thesis. Several AI models work it into a research paper together: they argue about the thesis, search the
literature, outline, draft, review each other, revise, and compile a cited PDF. Every sentence shows which model wrote it,
every change is a version you can compare or restore, and you can keep editing by hand or send any part back to the models.

It works with hosted models (Anthropic and any OpenAI-compatible API) and local ones (Ollama, LM Studio, llama.cpp, vLLM),
mixed freely in one paper.

## Run it

You need Rust 1.94+, Node 22+, a TeX distribution with `latexmk`, and `pandoc` for the non-PDF export formats.

```bash
cd web && npm ci && npm run build && cd ..
```

```bash
cargo run --release -p server
```

Open http://127.0.0.1:8787, create an account, and add the **Offline demo** provider in Settings to try the whole flow
without any API key. The demo writes placeholder text; add a real provider to get a real paper.

With Docker (the image includes TeX Live and pandoc):

```bash
docker build -t tractate .
```

```bash
docker run -p 8787:8787 -v tractate-data:/var/lib/tractate/data --env-file .env tractate
```

Settings are environment variables, documented in [.env.example](.env.example).

## How a paper is written

A run is a pipeline of phases. Each phase fans work out to the models in parallel and commits its result as a version.

| Phase | What happens |
| --- | --- |
| Deliberate | Every model states its reading of the thesis, the strongest case and the objections. They critique each other. The lead model settles the disagreements in a brief. |
| Research | The brief's queries go to OpenAlex, Crossref and arXiv. Results are merged, and the models screen them and record what each source shows. |
| Outline | The lead proposes sections and assigns sources; the others review the plan; the lead revises it. |
| Draft | Sections are written in parallel, each by a different model. Each draft must pass a LaTeX check before it is committed. |
| Review | A different model reviews each section; its author revises. Deeper runs repeat this. |
| Integrate | The lead reads the whole paper, writes an editorial memo and assigns fixes. Then the abstract and title are written. |
| Finalize | The paper is labelled as AI-generated, compiled, and marked as the final version. |

After that you can iterate on the whole paper or one section with any of your models, by one of three strategies:
a direct edit, a review by one model followed by a revision by another, or a debate where every model proposes a change
and one writes the result.

Rules the pipeline enforces in code, not by asking the models nicely:

- **Only retrieved sources can be cited.** A citation key that is not in the paper's source list is removed before the text
  is committed. Models see titles, authors, venues and abstracts, never an invitation to recall references from memory.
- **Nothing that fails to compile is kept.** A section that does not compile is sent back to its author to repair, twice;
  after that its text is kept and its markup is dropped.
- **A failing model does not stop the run.** Its work passes to the next model, and the event log says so.
- **Runs survive restarts.** The queue is in the database. A run whose worker dies is marked failed and can be started again.

The models' positions, critiques, reviews and reasoning summaries are kept with the paper and shown in the interface.

## Layout

| Path | What it is |
| --- | --- |
| `crates/tex` | LaTeX document model, word-level attribution, citation checks, sandboxed compilation |
| `crates/llm` | Anthropic and OpenAI-compatible clients behind one interface; guard against requests to private addresses |
| `crates/research` | OpenAlex, Crossref and arXiv search, deduplication, BibTeX |
| `server` | Accounts, storage, the run queue and pipeline, exports, the HTTP API ([docs/API.md](docs/API.md)) |
| `web` | The interface (React, TypeScript, CodeMirror) |
| `legal` | Policy templates served at `/legal/…` |
| `tools` | The license audit and a stand-in for the scholarly indexes, for offline testing |

## Tests

```bash
cargo test --workspace
```

```bash
cd web && npm test && npm run e2e
```

The Rust tests run the whole pipeline in-process against recorded index responses and stand-in model servers. No test
calls a real model provider or the real scholarly indexes.

## Scaling

One process serves the web app and runs the worker. To scale out, run `tractate serve` with `WORKER=false` and any number
of `tractate worker` processes against the same `DATA_DIR`; the queue hands each run to exactly one worker. The limits are
`MAX_PARALLEL_RUNS` per worker, `MAX_PARALLEL_AGENTS` per run, and a per-provider limit you set next to each API key.
Storage is SQLite, which suits one machine. Past that, the storage layer (`server/src/store.rs`) is the part to move to a
networked database.

## Security

- Passwords are hashed with Argon2id. Session cookies are `HttpOnly`, `SameSite=Lax`, and `Secure` when `PUBLIC_URL` is
  `https://`; only a hash of the session token is stored.
- Provider API keys are encrypted at rest (AES-256-GCM) with a key from `SECRET_KEY` or `DATA_DIR/secret.key`. They are
  never returned by the API or included in data exports.
- LaTeX runs with shell escape off, in a temporary directory, with file reads restricted, a time limit and resource limits.
- Provider addresses on private networks are refused unless `ALLOW_PRIVATE_PROVIDER_HOSTS=true`.
- The page loads nothing from other sites. A strict Content-Security-Policy is set on every response.

Run it behind a reverse proxy that terminates TLS, and set `PUBLIC_URL` to the `https://` address.

## Before you open it to the public

The software does its part of the list below. The items marked **you** are decisions and paperwork only the operator
can do. The documents in `legal/` are templates written to match what the code does; they are not legal advice. Have a
lawyer review them for your jurisdiction before launch.

| Topic | What the software does | What you must do |
| --- | --- | --- |
| Operator identity | Shows your name, address and contact emails in the policies, the footer and emails. Warns at start-up while they are unset. | Set `OPERATOR_NAME`, `OPERATOR_ADDRESS`, `CONTACT_EMAIL`, `PRIVACY_EMAIL`, `COPYRIGHT_AGENT`, `GOVERNING_LAW`. |
| Terms and privacy | Sign-up requires ticking a box that links both documents. The acceptance, document version and time are recorded. | Review the templates. When you change one, change its `version` so new acceptances record the new version. |
| Age | Sign-up requires confirming the minimum age (16 by default). The service is not directed at children and collects no data from them knowingly. | Do not lower `MINIMUM_AGE` below what your law allows without parental-consent tooling, which this software does not have. |
| Marketing email | A separate, unticked opt-in. Every announcement carries a one-click unsubscribe link and header, and your postal address. Nothing else is ever emailed. | Only use `tractate broadcast` for people who opted in (it enforces this). |
| Cookies and tracking | One strictly necessary session cookie. No analytics, trackers or third-party requests by default. An optional analytics script loads only after consent. | If you set `ANALYTICS_SCRIPT_URL`, add that provider to the sub-processor list. |
| Data minimisation | Stores an email address, a password hash and the content people create. No IP addresses, user agents or device data are stored. | Keep your reverse proxy's access logs short, and say how long you keep them in the privacy policy. |
| Retention | Deletes expired sessions, run logs after `LOG_RETENTION_DAYS`, cached PDFs after `PDF_CACHE_DAYS`, and accounts with no sign-in for `INACTIVE_ACCOUNT_DAYS`. The policy pages state the configured numbers. | Set `BACKUP_RETENTION_DAYS` to what your backups really do. |
| Access and deletion | Settings has a full data export (JSON) and immediate account deletion, which also deletes cached PDFs. | Answer requests that arrive by email within your legal deadline. |
| Sub-processors and DPAs | Publishes a sub-processor list. Each person chooses which model provider receives their text; the scholarly indexes receive search queries only. | List your hosting and email providers. Sign data processing agreements with them. Offer the DPA template to business customers if you act as their processor. |
| AI labelling | Each paper ends with an AI-generation statement naming the models. PDFs and other exports carry "AI-generated text" in their metadata. The interface colours text by author. | Do not remove the statement from papers you publish as the operator. |
| Copyright complaints | Publishes a complaints procedure and your agent's contact. | In the United States, safe harbour requires registering your agent with the Copyright Office. Do that if it applies to you. |
| Billing | There is none: no prices, subscriptions, renewals or fees, and the refund page says so. | If you add paid plans, you must add clear pricing, renewal disclosure, easy cancellation and a refund policy first. |
| Claims | The interface and documents make no uptime, certification or performance promises, and show no testimonials or customer logos. | Do not add claims you cannot prove (for example SOC 2). State an uptime commitment only if you can measure and meet it. |
| Open-source licenses | `/legal/licenses` lists every bundled component; full texts are at `/third-party-licenses.txt`. All are permissive. | Run `node tools/third-party.mjs` after changing dependencies. If you distribute the Docker image, you also distribute TeX Live and pandoc and must meet their licenses (GPL, LPPL). |
| Accessibility | Keyboard operable, visible focus, labelled controls, text alternatives, and colour contrast checked by tests. | Test with the assistive technology your users rely on. |
| Name | "Tractate" was chosen after a search of existing products. Trademark registers were not searched. | Run a trademark clearance search before you market under this name, or set `APP_NAME`. |

## Operator commands

| Command | Use |
| --- | --- |
| `tractate serve` | The web server and worker |
| `tractate worker` | A worker only |
| `tractate purge` | Apply the retention limits now (the server also does this every six hours) |
| `tractate set-password <email>` | Reset a lost password, read from standard input. There is no reset-by-email. |
| `tractate broadcast <subject> <file>` | Email an announcement to people who opted in |
