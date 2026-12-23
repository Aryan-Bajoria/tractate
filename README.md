# Tractate

Type in a thesis. Several AI models work it into a research paper together: they argue about the thesis, search the
literature, outline, draft, review each other, revise, and compile a cited PDF. Every sentence shows which model wrote it,
every change is a version you can compare or restore, and you can keep editing by hand or send any part back to the models.

It works with hosted models (Anthropic and any OpenAI-compatible API) and local ones (Ollama, LM Studio, llama.cpp, vLLM),
mixed freely in one paper.

## Run it

It is developed and tested on Linux (Ubuntu 24.04). On macOS or Windows, use Docker: the server does not build on
Windows, and outside Linux it cannot confine TeX, so PDF builds are switched off.

With Docker (the image includes TeX Live and pandoc):

```bash
docker build -t tractate .
```

```bash
docker run --rm -p 127.0.0.1:8787:8787 -v tractate-data:/var/lib/tractate/data -e PUBLIC_URL=http://127.0.0.1:8787 tractate
```

If the page says that the server cannot build PDFs, the container runtime does not offer the kernel's confinement
(Landlock). The image was tested with Docker Engine on Linux; Docker Desktop's own kernel may differ. For a trial where
you are the only account, add `-e ALLOW_UNCONFINED_BUILDS=true` to the command above.

Without Docker you need Rust 1.94+, Node 22+, a TeX distribution with `pdflatex` and `bibtex`, and `pandoc` for the
non-PDF export formats. PDF builds and conversions need Linux 5.13 or later, whose kernel can confine them (see
[Security](#security)).

```bash
cd web && npm ci && npm run build && cd ..
```

```bash
cargo run --release -p server
```

Either way, open http://127.0.0.1:8787, create an account, and add the **Offline demo** provider in Settings to try
the whole flow without any API key. The demo writes placeholder text; add a real provider to get a real paper.

Settings are environment variables, documented in [.env.example](.env.example). With Docker, pass a file of them with
`--env-file` and set `BIND=0.0.0.0:8787` in it, so that the server listens on the container's published port.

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

The models' positions, critiques, reviews and reasoning summaries are shown in the interface next to the paper. They are
deleted `LOG_RETENTION_DAYS` after the run; the paper and its version history stay.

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

```bash
cd web && npm run e2e:live
```

The Rust tests run the whole pipeline in-process against recorded index responses and stand-in model servers. `e2e` drives
the interface in a browser against a mock of the API; `e2e:live` drives it against the real server, with a real LaTeX
build, the offline demo models and recorded index responses. No test calls a real model provider or the real scholarly
indexes. To ask each real index one question from your own machine:

```bash
cargo test -p research --test live -- --ignored
```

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
- A paper's LaTeX is untrusted input. `pdflatex`, `bibtex` and `pandoc` are started directly, so no shell or build
  driver sees a file name from a paper, with shell escape off, an empty environment, and limits on time, memory and
  output. The Linux kernel (Landlock) confines them to their own temporary folder plus the read-only system
  directories that hold programs, fonts and TeX packages. Keep nothing private in `/usr/share`, `/usr/lib`,
  `/usr/local/share` or `/opt/texlive`. From Linux 6.7 the kernel also cuts them off from the network; on older
  kernels the server says at start that it cannot, and builds still run. Where the kernel cannot confine files at all
  (before Linux 5.13, on other systems, or in a container runtime that blocks Landlock), PDF builds and conversions
  are switched off and the interface says so. `ALLOW_UNCONFINED_BUILDS=true` runs them anyway; then a paper can read
  any file the server can, so use it only where every account is trusted.
- One build has `LATEX_TIMEOUT_SECS` for all of its passes together. A PDF over 20 MB is discarded, a paper whose
  parsed form exceeds 4 MB is not converted, and the PDF cache is kept under 1 GB by dropping its oldest files.
- A reply from a model provider is cut off beyond 8 MB (64 MB of stream events for Anthropic-kind providers), and a
  model list after 5,000 entries, because a provider's address is chosen by the account that adds it.
- Each account is limited to 500 papers, 2,000 versions of a paper, 2 MB of source per version, three runs queued or
  running, one PDF build and one provider test at a time, and twelve open event streams. Queued runs are handed out in
  turn, so one person's backlog does not delay everyone else's.
- Provider addresses on private networks are refused unless `ALLOW_PRIVATE_PROVIDER_HOSTS=true`.
- The page loads nothing from other sites. A Content-Security-Policy that allows scripts only from the site itself is
  set on every response.
- A backup that holds both the database and `secret.key` can decrypt the stored API keys. Keep the key apart from the
  database backups, or pass it as `SECRET_KEY`.

A reverse proxy is required, not optional. The server refuses to start with a `PUBLIC_URL` that is neither a loopback
address nor `https://`, and it sets no connection limits or timeouts for slow clients itself. Run it behind a proxy
(Caddy, nginx) that terminates TLS, limits connections and request rates per address, and times out idle connections.

Known limits of the built-in protections:

- Eight wrong passwords lock sign-in for that email address for fifteen minutes, whether they are tried at sign-in or
  in a signed-in session. Someone who knows an address can keep its owner locked out. Rate limiting by network
  address is left to the proxy, because the server stores no addresses.
- Sign-up is open and not throttled by the server, and each sign-in or sign-up costs it a slow password hash. Four
  hashes run at once and 32 more may wait; beyond that the server answers "busy" until the queue drains. Limit request
  rates for `/api/auth/` at the proxy, or set `SIGNUP_ENABLED=false` and create accounts yourself.
- Many accounts building slow documents at once make everyone's builds wait: each account gets one build at a time,
  but there is no fair queue between accounts.
- Sign-up says when an email address already has an account. There is no email verification, no password reset by
  email (`tractate set-password` does it), and no second factor.
- A paper's LaTeX can learn whether a file exists at a path on the server, though not read it: the kernel's
  confinement covers opening files, not asking about them.
- Storage is limited by the counts above, not by bytes, apart from the PDF cache. Watch the disk that holds `DATA_DIR`.

## Before you open it to the public

The software does its part of the list below. The items marked **you** are decisions and paperwork only the operator
can do. The documents in `legal/` are templates written to match what the code does; they are not legal advice. Have a
lawyer review them for your jurisdiction before launch.

| Topic | What the software does | What you must do |
| --- | --- | --- |
| Operator identity | Shows your name, address and contact emails in the policies, the footer and emails. With a public `PUBLIC_URL` it refuses to start while any of them, `SUBPROCESSORS` or `BACKUP_RETENTION_DAYS` is unset; on a loopback address it only warns. | Set `OPERATOR_NAME`, `OPERATOR_ADDRESS`, `CONTACT_EMAIL`, `PRIVACY_EMAIL`, `COPYRIGHT_AGENT`, `GOVERNING_LAW`. |
| Terms and privacy | Sign-up requires ticking a box that links both documents. The acceptance, document version and time are recorded. When a document's `version` changes, each person is asked to accept the new one the next time they use the service, and that is recorded too. | Review the templates. When you change one, change its `version`. The software sends no advance notice of a change; give it yourself where the law requires it. |
| Age | Sign-up requires confirming the minimum age (16 by default; the server refuses a setting below 13). The service is not directed at children and collects no data from them knowingly. There is no parental-consent flow, so younger people may not register. | Do not lower `MINIMUM_AGE` below what your law allows. Delete an account you learn belongs to a child (`tractate delete-account`). |
| Marketing email | A separate, unticked opt-in. Every announcement carries an unsubscribe link, the one-click header mail clients use, and your postal address. `tractate broadcast` sends only to people who opted in. Nothing else is ever emailed. | Addresses are not verified at sign-up. Confirm that each opted-in address belongs to its owner before your first announcement; the software has no confirmation step. |
| Cookies and tracking | One strictly necessary session cookie. No analytics, trackers or third-party requests. An optional analytics script, which must be hosted on the site itself, loads only after consent. | If you set `ANALYTICS_SCRIPT_URL`, describe what it stores in `legal/cookies.md`, and add its provider to `SUBPROCESSORS` if another company processes the data. |
| Data minimisation | Stores an email address, a password hash and the content people create. No IP addresses, user agents or device data are stored. | Keep your reverse proxy's access logs short, and say how long you keep them in the privacy policy. |
| Retention | Deletes expired sessions, run logs and model notes after `LOG_RETENTION_DAYS`, cached PDFs after `PDF_CACHE_DAYS`, and accounts with no sign-in for `INACTIVE_ACCOUNT_DAYS` (without a reminder; the terms say so). The policy pages state the configured numbers. | Set `BACKUP_RETENTION_DAYS` to what your backups really do, or `0` if you keep none. |
| Access and deletion | Settings has a data export (JSON, without the password, session tokens and API keys) and immediate account deletion, which also deletes cached PDFs. Deleted rows are overwritten in the database file. | Answer requests that arrive by email within your legal deadline, using `tractate delete-account`, `delete-paper` and `set-email`. |
| Sub-processors and DPAs | Publishes the sub-processor list from `SUBPROCESSORS`. Each person chooses which model provider receives their text; the scholarly indexes receive search queries only. | List your hosting, backup and email providers in `SUBPROCESSORS`. Sign data processing agreements with them. Offer the DPA template to business customers if you act as their processor. |
| AI labelling | A paper gets an AI-generation statement naming the models as soon as a run puts model text into it. PDFs carry "AI-generated text" in their metadata, and so do the other exports of any version with model-attributed text. The interface colours text by author. People can edit the statement; the acceptable-use policy forbids removing it where disclosure is required. | Do not remove the statement from papers you publish as the operator. |
| Copyright complaints | Publishes a complaints procedure and your copyright contact. `tractate delete-paper` removes a paper. | In the United States, safe harbour requires registering a designated agent with the Copyright Office and keeping the registration current. Do that if it applies to you. |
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
| `tractate set-email <email> <new-email>` | Correct an account's email address |
| `tractate delete-account <email>` | Delete an account and everything in it, for a verified deletion request or a closed account |
| `tractate delete-paper <id>` | Delete one paper and its history, for example after a copyright complaint |
| `tractate broadcast <subject> <file>` | Email an announcement to people who opted in |
