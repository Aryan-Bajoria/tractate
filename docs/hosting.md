# Hosting Tractate for other people

Running Tractate for yourself needs none of this: the [README](../README.md#run-it) is enough. This page is for anyone
who wants to put an instance in front of other people. Read the [security design](security-design.md) first.

## Scaling

One process serves the web app and runs the worker. To scale out, run `tractate serve` with `WORKER=false` and any number
of `tractate worker` processes against the same `DATA_DIR`; the queue hands each run to exactly one worker. The limits are
`MAX_PARALLEL_RUNS` per worker, `MAX_PARALLEL_AGENTS` per run, and a per-provider limit you set next to each API key.
Storage is SQLite, which suits one machine. Past that, the storage layer (`server/src/store.rs`) is the part to move to a
networked database.

## Before you open it to other people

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
