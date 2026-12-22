---
title: Data Processing Addendum
version: "2026-12-22"
---

Effective {{effective_date}}

This addendum is for organisations that use {{brand}} as the controller of their users' personal data, for example a university department whose members use an instance that we host. It becomes part of the agreement between that organisation and us once both have agreed to it in writing.

It does not apply to people who use {{brand}} on their own account. The [Privacy Policy](/legal/privacy) covers them.

"GDPR" means Regulation (EU) 2016/679 and, where it applies, the UK GDPR. "Controller", "processor", "personal data", "processing", "data subject" and "personal data breach" have the meanings the GDPR gives them.

## 1. Parties

- **Controller ("you"):** the organisation named in the signature block.
- **Processor ("we"):** {{operator_name}}, {{operator_address}}. Data protection contact: {{privacy_email}}.

## 2. Subject matter and duration

We process personal data on your behalf only to provide {{brand}} to the users you authorise. This addendum applies for as long as we do so, including after the agreement ends until the data has been deleted or returned under section 11.

## 3. Nature and purpose of the processing

We host, store, organise, transmit and delete data so that your users can hold accounts, configure model providers, run AI-assisted research and writing of academic papers, see attribution and version history, and edit, compile and export papers.

On your instruction, this includes:

- sending thesis text, paper text, bibliographic records, the models' notes and instructions to the model providers your users select for a run;
- sending search queries that the models write from a thesis, or the thesis text itself, to OpenAlex, Crossref and arXiv when a run uses literature search.

## 4. Personal data and data subjects

**Data subjects**

- Your users, for example staff, researchers and students.
- People named or described in content your users enter.
- Authors named in bibliographic records.

**Types of personal data**

- Account email address, password hash (Argon2id), and the times the account was created and last signed in.
- Consent records: versions of the terms and privacy policy accepted and when, age confirmation, marketing choice and when it was made.
- Session records: a hash of the session token, creation time and expiry time.
- Model provider settings and API keys. Keys are encrypted at rest, apart from their last four characters.
- Papers: thesis, LaTeX source, bibliography, saved versions and their authors, run records (models, settings, instructions, outcome, provider error messages, token counts), model deliberation notes and reviews, run activity logs, cached PDFs.
- Bibliographic records: titles, authors, abstracts, DOIs, and the models' note on each source.

The service is not designed for special categories of personal data or for data about criminal convictions and offences. You are responsible for whether your users enter such data.

## 5. Your instructions

We process the personal data only on your documented instructions, including as regards transfers to another country, unless a law that applies to us requires otherwise. In that case we tell you before processing, unless that law forbids it.

Your instructions are this addendum, the agreement, the settings your users choose in the service, and any further written instruction that you and we agree. We tell you without delay if we think an instruction breaks data protection law.

## 6. Confidentiality

Everyone we authorise to process the personal data is bound by a duty of confidentiality.

## 7. Security

We take the measures that Article 32 GDPR requires, including those in Annex 1. We may change the measures as long as the level of protection does not fall.

## 8. Sub-processors

- **Authorisation.** You give us general authorisation to use the sub-processors listed on the [Sub-processors](/legal/subprocessors) page.
- **Notice of changes.** We update that page at least 14 days before a new or replacement sub-processor starts, where practicable, and in every case before it processes your data.
- **Objection.** You may object in writing, on reasonable data protection grounds, before the sub-processor starts. We will work with you to resolve the objection. If we cannot, you may end the agreement.
- **Same obligations.** We bind each sub-processor by contract to data protection obligations equivalent to those in this addendum. We remain responsible to you for what our sub-processors do.
- **Not sub-processors.** The model providers your users configure act under your or your users' own accounts and agreements. They, and the scholarly indexes named in section 3, are recipients that you instruct us to send data to. They are not our sub-processors.

## 9. Help with data subjects' requests

The service lets each user export their data (Settings → Account → Export my data) and delete their account (Settings → Account → Delete account).

Taking into account the nature of the processing, we help you by appropriate technical and organisational measures to respond to requests from data subjects. If a data subject sends a request to us, we pass it to you without undue delay and do not answer it ourselves unless you instruct us to.

## 10. Help with security, breaches and assessments

Taking into account the nature of the processing and the information available to us, we help you to meet your duties under Articles 32 to 36 GDPR: security, breach notification, data protection impact assessments and prior consultation.

We notify you without undue delay after we become aware of a personal data breach that affects your data. The notice describes, as far as we know it, the nature of the breach, the categories and approximate number of data subjects and records concerned, the likely consequences, and the measures taken or proposed. If we do not have all of this at once, we send it in stages.

## 11. Deletion or return

When the service ends, you choose whether we delete the personal data or return it. Return is by each user's own export in the service (Settings → Account → Export my data); the service has no organisation-wide export. We then delete the data from our live systems. {{backups}} We keep a copy longer only if a law that applies to us requires it.

## 12. Information and audits

We make available to you all information necessary to show that we meet the obligations in Article 28 GDPR. We allow for and contribute to audits, including inspections, carried out by you or by an auditor you appoint. Audits need reasonable written notice, take place in business hours, are subject to confidentiality, and do not give access to other customers' data.

## 13. Transfers to other countries

We transfer the personal data to another country only on your instructions, and only where a safeguard that data protection law accepts covers the transfer. This addendum does not itself put any transfer mechanism in place. If the processing you ask for needs one, you and we must agree it in writing before the transfer starts.

## 14. Your responsibilities

You are responsible for:

- having a lawful basis for the processing and giving your users the privacy information the law requires;
- making sure your instructions are lawful;
- deciding which model providers your users may use, and having the agreements with those providers that you need.

## 15. Order of precedence

If this addendum and the rest of the agreement conflict on the processing of personal data, this addendum prevails. Nothing in the agreement limits the rights of data subjects or of supervisory authorities under the GDPR.

## Annex 1: Security measures

- Passwords are stored only as Argon2id hashes.
- API keys are encrypted at rest with AES-256-GCM. Only their last four characters are kept readable.
- The session cookie is HttpOnly.
- A Content-Security-Policy allows scripts only from the service's own site.
- LaTeX is compiled without shell access and may read and write only its own working folder.
- Each user can reach only their own data.

## Signatures

| | Controller | Processor |
|---|---|---|
| Legal name | | {{operator_name}} |
| Address | | {{operator_address}} |
| Signed by (name and role) | | |
| Signature | | |
| Date | | |
