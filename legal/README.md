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

Set every placeholder in the server configuration. Use only these. An unset placeholder must never reach a visitor.

| Placeholder | Set it to |
|---|---|
| `{{brand}}` | The product name shown to users |
| `{{operator_name}}` | The full legal name of the person or company that operates this instance |
| `{{operator_address}}` | A postal address at which the operator can be reached and served |
| `{{contact_email}}` | A monitored mailbox for general contact, complaints and refund questions |
| `{{privacy_email}}` | A monitored mailbox for privacy and data requests. The Privacy Policy promises a reply within one month |
| `{{copyright_agent}}` | The name and contact details (postal address, email, phone) of the person designated to receive copyright notices |
| `{{governing_law}}` | The governing law and the courts or venue, worded to read correctly after "Governing law and venue:" |
| `{{site_url}}` | The public address of this instance |
| `{{minimum_age}}` | The minimum age, as a number. It must equal the age enforced at registration |
| `{{session_days}}` | Days until a sign-in session expires. It must equal the enforced value |
| `{{log_retention_days}}` | Days after a run until its activity logs and deliberation notes are deleted. It must equal the enforced value |
| `{{pdf_cache_days}}` | Days until a cached PDF is deleted. It must equal the enforced value |
| `{{inactive_account_days}}` | Days without a sign-in after which an account and its content are deleted. It must equal the enforced value |
| `{{backup_days}}` | The longest time a deleted record can survive in any backup you keep |
| `{{effective_date}}` | The date the current versions take effect |

## Pre-launch checklist

**Operator details**

- [ ] Fill in every operator placeholder with real details. Check that both mailboxes are monitored.
- [ ] If the law requires you to appoint a data protection officer or a representative in the EU or the UK, add their contact details to section 1 of `privacy.md`.
- [ ] Have counsel set `{{governing_law}}` and review the liability section of `terms.md`. It contains no monetary cap, because none was specified.

**Sub-processors and data processing agreements**

- [ ] Replace the "None listed yet" row in `subprocessors.md` with every company that processes personal data for you: hosting, backups, email delivery, and any reverse proxy or content delivery network. Give name, purpose and location.
- [ ] Sign a data processing agreement with each of them before any personal data reaches it.
- [ ] If any of them processes data in another country, put the transfer safeguard the law requires in place. The templates do not name a mechanism. Add one to `privacy.md` and `dpa.md` only once it exists.
- [ ] Decide how customers accept `dpa.md` and keep the signed copies.

**Copyright agent**

- [ ] Designate a copyright agent and set `{{copyright_agent}}`.
- [ ] If you want the US DMCA safe harbour (17 U.S.C. § 512), register the agent with the U.S. Copyright Office, keep the published contact details the same as the registered ones, and keep the registration current. Registrations expire and must be renewed. The template does not say the agent is registered. Do not add that statement unless it is true.

**Retention**

- [ ] Set the retention placeholders to the values the server actually enforces. If you change a value in the configuration, the documents must show the same value.
- [ ] Set `{{backup_days}}` to match your real backup rotation. If you keep no backups, reword the backup sentences in `terms.md`, `privacy.md` and `dpa.md`.
- [ ] Find out whether your host or reverse proxy keeps access logs, what they contain and for how long. Add the retention period to section 3 of `privacy.md`, or turn the logs off.

**Age**

- [ ] Confirm that `{{minimum_age}}` suits every market you serve. The age of digital consent differs between countries, and there is no parental-consent flow.

**Transport security**

- [ ] Serve the site over HTTPS only. The templates make no statement about encryption in transit, because that depends on your configuration.

**Analytics, if you enable it**

- [ ] Name the analytics provider in `cookies.md` and list each cookie or storage item it sets, with purpose and duration.
- [ ] Add the provider to section 4 of `privacy.md` and to `subprocessors.md`.
- [ ] Check that the script does not load before the visitor opts in.

**Marketing email, if you send it**

- [ ] Send it only to people who ticked the marketing box. Check that the unsubscribe link in every message works without signing in.
- [ ] Add your email delivery provider to `subprocessors.md`.

**When things change**

- [ ] When you change the terms or the privacy policy materially, change `version` and `{{effective_date}}`, give notice, and prompt existing users to accept the new version.
- [ ] Update `subprocessors.md` at least 14 days before a new sub-processor starts.
- [ ] Before you introduce any paid plan, update section 13 of `terms.md`, `refunds.md`, `privacy.md` (payment data and the payment processor) and `subprocessors.md`. `refunds.md` already commits you to clear pricing, renewal reminders, cancellation from Settings and a 14-day refund on first purchase.
- [ ] Before you add any way to share or publish papers, revisit `copyright.md`, `terms.md` and `privacy.md`. They state that papers are private.

## Claims these templates do not make

The templates state only what the software does. Do not add any of the following unless it is true for your deployment and you can prove it:

- security certifications or audits, such as SOC 2, ISO 27001, HIPAA or penetration tests;
- an uptime percentage or a service level agreement;
- a statement that data stays in a particular country or region;
- a named international transfer mechanism;
- customer names, logos, testimonials or usage figures.
