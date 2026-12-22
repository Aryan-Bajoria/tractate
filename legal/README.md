# Legal templates: notes for the operator

This file is not served to users.

The Markdown files in this directory are templates. The server fills in the placeholders, renders the files to HTML and serves them. **They are not legal advice.** They describe how the software behaves out of the box. Before you launch, have counsel qualified in your jurisdiction, and in the markets you serve, review every document.

You are the operator. Once you publish these documents they are your statements, and you are answerable for them. If your deployment differs from what a document says, change the document or change the deployment.

## Files

| File | Slug | Purpose |
|---|---|---|
| `terms.md` | `terms` | Terms of Service. Acceptance is recorded at sign-up |
| `privacy.md` | `privacy` | Privacy Policy. Acceptance is recorded at sign-up |
| `cookies.md` | `cookies` | Cookie Policy |
| `refunds.md` | `refunds` | Refund and Cancellation Policy |
| `acceptable-use.md` | `acceptable-use` | Acceptable Use Policy, part of the terms |
| `copyright.md` | `copyright` | Copyright notice and counter-notice procedure |
| `subprocessors.md` | `subprocessors` | Sub-processor list |
| `dpa.md` | `dpa` | Data Processing Addendum for customers who are controllers |
| `ai-disclosure.md` | `ai-disclosure` | AI Transparency Notice |

The documents link to each other as `/legal/` followed by the slug, for example `/legal/privacy`. If your deployment serves them at other addresses, change the links. `terms.md` also links to `/legal/licenses`, the open-source licence list, which is not one of these templates. Make sure that page exists.

## Front matter and versions

Each file starts with a `title` and a `version`. The `version` of `terms.md` and `privacy.md` is what the server records when a person accepts them. Change it whenever you change the text.

## Placeholders

The server fills these from its configuration. Use only these. A site with a public `PUBLIC_URL` refuses to start until the operator details, `SUBPROCESSORS` and `BACKUP_RETENTION_DAYS` are set, so that nobody is asked to accept documents with blanks. On a loopback address, unset values show as "[not yet provided by the operator]".

| Placeholder | Set it to |
|---|---|
| `{{brand}}` | The product name shown to users |
| `{{operator_name}}` | The full legal name of the person or company that operates this instance |
| `{{operator_address}}` | A postal address at which the operator can be reached and served |
| `{{contact_email}}` | A monitored mailbox for general contact, complaints and refund questions |
| `{{privacy_email}}` | A monitored mailbox for privacy and data requests. The Privacy Policy promises a reply within one month |
| `{{copyright_agent}}` | The name and contact details (postal address, email, phone) of the person who receives copyright notices |
| `{{governing_law}}` | The governing law and the courts or venue, worded to read correctly after "Governing law and venue:" |
| `{{site_url}}` | The public address of this instance |
| `{{minimum_age}}` | The minimum age, as a number. It must equal the age enforced at registration |
| `{{session_days}}` | Days until a sign-in session expires. It must equal the enforced value |
| `{{log_retention_days}}` | Days after a run until its activity logs and deliberation notes are deleted. It must equal the enforced value |
| `{{pdf_cache_days}}` | Days until a cached PDF is deleted. It must equal the enforced value |
| `{{inactive_account_days}}` | Days without a sign-in after which an account and its content are deleted. It must equal the enforced value |
| `{{backups}}` | A sentence built from `BACKUP_RETENTION_DAYS`: the longest time a deleted record can survive in any backup you keep, or, for `0`, that you keep no backups |
| `{{subprocessors}}` | Table rows built from `SUBPROCESSORS`: `Name \| Purpose \| Location` entries separated by `;`, or `none` |
| `{{effective_date}}` | Not a setting. It is the `version` in the front matter of each file, so write versions as dates |

## Pre-launch checklist

**Operator details**

- [ ] Fill in every operator placeholder with real details. Check that both mailboxes are monitored.
- [ ] If the law requires you to appoint a data protection officer or a representative in the EU or the UK, add their contact details to section 1 of `privacy.md`.
- [ ] Have counsel set `{{governing_law}}` and review the liability section of `terms.md`. It contains no monetary cap, because none was specified.

**Sub-processors and data processing agreements**

- [ ] Set `SUBPROCESSORS` to every company that processes personal data for you: hosting, backups, email delivery, and any reverse proxy or content delivery network. Give name, purpose and location. Use `none` only if you run everything on your own equipment.
- [ ] Sign a data processing agreement with each of them before any personal data reaches it.
- [ ] If any of them processes data in another country, put the transfer safeguard the law requires in place. The templates do not name a mechanism. Add one to `privacy.md` and `dpa.md` only once it exists.
- [ ] Decide how customers accept `dpa.md` and keep the signed copies.

**Copyright complaints**

- [ ] Name the person who receives copyright notices in `{{copyright_agent}}`.
- [ ] If you want the US DMCA safe harbour (17 U.S.C. § 512), register that person as your designated agent with the U.S. Copyright Office, keep the published contact details the same as the registered ones, and keep the registration current. Registrations expire and must be renewed. The template says "copyright contact", not "designated agent". Do not change that unless the registration exists.
- [ ] Removing a paper (`tractate delete-paper <id>`) deletes it for good. `copyright.md` says so and says the user may add the material again after a valid counter-notice. Have counsel confirm that this procedure is enough for the protection you rely on.

**Retention**

- [ ] Set the retention placeholders to the values the server actually enforces. If you change a value in the configuration, the documents must show the same value.
- [ ] Set `BACKUP_RETENTION_DAYS` to match your real backup rotation, or to `0` if you keep no backups.
- [ ] Back up the data folder and the secret key separately. A backup that holds both the database and the key file can decrypt the stored API keys.
- [ ] Find out whether your host or reverse proxy keeps access logs, what they contain and for how long. Add the retention period to section 3 of `privacy.md`, or turn the logs off.

**Age**

- [ ] Confirm that `{{minimum_age}}` suits every market you serve. The age of digital consent differs between countries, and there is no parental-consent flow.

**Transport security**

- [ ] Serve the site over HTTPS only; the server refuses a public `PUBLIC_URL` that is not `https://`. The templates make no statement about encryption in transit, because that depends on your reverse proxy.
- [ ] Leave `ALLOW_UNCONFINED_BUILDS` off. `privacy.md` and `dpa.md` say that LaTeX may read and write only its own working folder, which is true only while the kernel confines it. If you turn the setting on, take that sentence out of both.

**Analytics, if you enable it**

- [ ] Name the analytics provider in `cookies.md` and list each cookie or storage item it sets, with purpose and duration.
- [ ] Add the provider to section 4 of `privacy.md` and to `subprocessors.md`.
- [ ] Check that the script does not load before the visitor opts in.

**Marketing email, if you send it**

- [ ] Send it only to people who ticked the marketing box (`tractate broadcast` does this). Check that the unsubscribe link in every message works without signing in.
- [ ] Addresses are not verified at sign-up, and the privacy policy says so. Before your first announcement, confirm that each opted-in address belongs to the person who ticked the box, for example with a confirmation message, or do not send. The software has no confirmation step.
- [ ] Add your email delivery provider to `subprocessors.md`.

**When things change**

- [ ] When you change the terms or the privacy policy, change the `version` in its front matter. Every existing user is then asked to accept the new version the next time they use the service, and the acceptance is recorded. The software sends no advance notice. If the law or your own terms require notice before a change takes effect, give it yourself.
- [ ] `terms.md` promises an email and time to export before you close an account for a breach. Send that email yourself, then use `tractate delete-account <email>`.
- [ ] For a request to correct an account email address, use `tractate set-email <email> <new-email>`. For a deletion request you have verified, use `tractate delete-account <email>`.
- [ ] Update `subprocessors.md` at least 14 days before a new sub-processor starts.
- [ ] Before you introduce any paid plan, update section 13 of `terms.md`, `refunds.md`, `privacy.md` (payment data and the payment processor) and `subprocessors.md`. `refunds.md` already sets the minimum any paid plan must meet: clear pricing, renewal reminders, online cancellation and a 14-day refund on first purchase.
- [ ] Before you add any way to share or publish papers, revisit `copyright.md`, `terms.md` and `privacy.md`. They state that papers are private.

## Claims these templates do not make

The templates state only what the software does. Do not add any of the following unless it is true for your deployment and you can prove it:

- security certifications or audits, such as SOC 2, ISO 27001, HIPAA or penetration tests;
- an uptime percentage or a service level agreement;
- a statement that data stays in a particular country or region;
- a named international transfer mechanism;
- customer names, logos, testimonials or usage figures.
