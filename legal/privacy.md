---
title: Privacy Policy
version: "2026-12-22"
---

Effective {{effective_date}}

This policy explains what personal data {{brand}} holds about you, why, for how long, who receives it, and how to use your rights. It covers the service at {{site_url}}.

## 1. Who is responsible for your data

{{operator_name}}, {{operator_address}} ("we", "us") is the controller of the personal data described here.

- Privacy questions and data requests: {{privacy_email}}
- General contact: {{contact_email}}

If an organisation, such as a university department, gives you access to {{brand}} under a data processing agreement with us, that organisation is the controller and we act as its processor. Its privacy notice applies to you, and you should send requests to it first.

## 2. What we hold, why, and for how long

| Data | Why we use it | Legal basis | How long we keep it |
|---|---|---|---|
| Account email address | To create your account, sign you in, and contact you about your account or the service where we need to | Contract | Until you delete your account, or until it has had no sign-in for {{inactive_account_days}} days |
| Password, stored only as an Argon2id hash. We never store the password itself | To check your password when you sign in | Contract | As for the account |
| When the account was created and when it last signed in | To apply the limit for inactive accounts | Legitimate interests (not keeping accounts nobody uses) | As for the account |
| Failed sign-in attempts for an email address, counted in memory only | To slow down password guessing | Legitimate interests (security) | 15 minutes. Never written to disk |
| Consent records: which versions of the Terms and Privacy Policy you accepted and when; your age confirmation; your marketing choice and when you made it | To be able to show what you agreed to and when | Legitimate interests (keeping a record of the agreement) and, for marketing consent, our legal obligation to be able to demonstrate it | As for the account |
| Your email address, used for marketing only if you opted in | To send you news about {{brand}} | Consent | Until you opt out or delete your account |
| Session records: a hash of the session token, and when the session was created and expires | To keep you signed in | Contract | Sessions expire after {{session_days}} days |
| Model provider settings (name, address, model names) and API keys. Keys are encrypted at rest. Their last four characters are kept readable so that you can tell keys apart; a key is never shown back in full | To connect to the model providers you chose | Contract | Until you remove the provider or delete your account |
| Papers: thesis, LaTeX source, bibliography, and the version history with who or which model each version and passage is attributed to. Your own saves made within ten minutes of each other are kept as one version | To write, show, attribute, version and export your papers | Contract | Until you delete the paper or your account |
| Run records: which models took part, the settings and instructions you gave, the outcome, any error message a provider returned, and token counts | To show what each run did and what it used | Contract | Until you delete the paper or your account |
| Model deliberation notes, including reviews, and run activity logs | To show you how a paper was produced | Contract | Deleted {{log_retention_days}} days after the run |
| Cached PDFs | To show and download a paper without compiling it again | Contract | Deleted after {{pdf_cache_days}} days and regenerated on demand |
| Bibliographic records returned by scholarly indexes (titles, authors, abstracts, DOIs), and the models' short note on what each source contributes | To build your paper's reference list | Contract with you; legitimate interests (accurate citation of published work) as regards the authors named | As for the paper |

The legal bases are those in Article 6(1) of the GDPR and the UK GDPR: contract (b), legal obligation (c), legitimate interests (f) and consent (a).

We do not check that an email address belongs to the person who registers with it.

You decide what goes into a thesis or a paper. Do not enter personal data about other people unless you are entitled to, and avoid sensitive personal data.

## 3. What we do not collect

We do not collect your name, phone number, postal address, date of birth, payment details, precise location, contacts or a device fingerprint.

The application itself does not record IP addresses or browser user-agent strings. The hosting infrastructure, or a reverse proxy in front of the application, may keep standard access logs that contain them. Such logs also record the addresses of the pages requested, which include unsubscribe links. Where such logs exist they are used to run and secure the service, on the basis of our legitimate interest in doing so.

## 4. Who receives your data

- **The model providers you select.** For each run we send your thesis, the paper text, the bibliographic records found for it, the models' notes and your instructions to the providers you chose for that run. We send no account identifier. They handle it under your own agreement with them and their own privacy terms. If a provider is a model server that you run, the data goes to the address you configured.
- **Scholarly indexes.** When a run uses literature search, we send search queries to OpenAlex, Crossref and arXiv. The models write the queries from your thesis; if they write none, the thesis text itself is sent. Requests to Crossref can carry our own contact email address, as Crossref asks. We send no account identifier.
- **Our sub-processors.** Providers of infrastructure for the service, such as hosting and email delivery, process data on our behalf. They are listed on the [Sub-processors](/legal/subprocessors) page.
- **Authorities.** We disclose personal data to a court, regulator or other authority only when the law requires us to.

We do not sell your personal data. We do not share it for advertising. We do not use your content to train AI models.

## 5. International transfers

The model providers you choose may process your data in other countries. Where that happens depends on which providers you choose and on your agreement with them. The scholarly indexes may also be located in other countries.

Where we ourselves transfer personal data to another country, for example to a sub-processor, we do so only with the appropriate safeguards that data protection law requires for that transfer. You can ask us at {{privacy_email}} which safeguard applies to your data.

## 6. How long we keep data

- Sessions expire after {{session_days}} days.
- Run activity logs and model deliberation notes are deleted {{log_retention_days}} days after the run.
- Cached PDFs are deleted after {{pdf_cache_days}} days. They are regenerated when you next ask for them.
- Papers and their versions are kept until you delete them or your account.
- Accounts that have had no sign-in for {{inactive_account_days}} days are deleted, together with their content.
- Deleting a paper or your account deletes it from our live systems at once, together with its cached PDFs. Any cached PDF that is missed is removed within {{pdf_cache_days}} days. {{backups}}

## 7. Security

We protect your data with these measures:

- Passwords are stored only as Argon2id hashes.
- API keys are encrypted at rest with AES-256-GCM. Only their last four characters are kept readable.
- The session cookie is HttpOnly, so scripts in the page cannot read it.
- A Content-Security-Policy allows scripts only from this site.
- LaTeX is compiled without shell access and may read and write only its own working folder.
- Each account can reach only its own data.

No system is completely secure. If a personal data breach affects you, we will tell you where the law requires us to.

## 8. Your rights

You can use most of your rights yourself, in the product, at any time.

| Right | How to use it |
|---|---|
| Access and portability | Settings → Account → Export my data. You get a JSON file of your account data and content. It leaves out your password, session tokens and API keys, apart from each key's last four characters |
| Erasure | Delete a single paper in the app, or use Settings → Account → Delete account. Account deletion is immediate and permanent and asks you to confirm once with your password |
| Rectification | Edit your papers and their titles in the app. A thesis cannot be changed once its paper exists; start a new paper instead. To correct your account email address, write to {{privacy_email}} |
| Restriction of processing | Write to {{privacy_email}} |
| Objection to processing based on legitimate interests | Write to {{privacy_email}} |
| Withdrawing consent to marketing email | Switch it off in Settings, or use the one-click unsubscribe link in any marketing email. The link works without signing in |
| Withdrawing consent to optional analytics | Where this site has optional analytics, a "Cookie settings" link in the footer lets you change your choice |
| Complaint | You can complain to the data protection supervisory authority where you live or work, or where you think the problem arose |

Withdrawing consent does not affect what was done before you withdrew it.

You can also send any request to {{privacy_email}}. We reply within one month. If a request is complex and the law allows us more time, we will tell you within that month and explain why. To protect your account, we may first ask you to confirm that you control its email address.

### If you live in California

You have the right to know what personal information we collect, use and disclose, to delete it, to correct it, and not to be discriminated against for using these rights. The tools and the address above give you all of these.

- We do not sell personal information.
- We do not share personal information for cross-context behavioural advertising.
- In the terms California law uses, we collect identifiers (your email address), account credentials (your password hash) and the content you create. We disclose them only to the recipients in section 4, for the purposes in section 2.
- An authorised agent can make a request for you. We will ask for proof that you authorised them.

## 9. Children

The service is not directed to children. To register you must confirm that you are at least {{minimum_age}} years old. We do not knowingly collect data from anyone younger. We have no process for collecting a parent's or guardian's consent, so use by anyone under {{minimum_age}} is not permitted. If we learn that we hold data from someone younger, we delete the account. If you believe a child has registered, write to {{privacy_email}}.

## 10. Cookies and local storage

We set one strictly necessary cookie, `sid`, to keep you signed in. Your browser's local storage holds your interface preferences and your cookie and analytics choice. We set no advertising cookies. No analytics or third-party scripts load by default. If we set up an optional analytics script, it loads only after you opt in.

The [Cookie Policy](/legal/cookies) has the details.

## 11. Automated decisions

We make no decisions about you by automated means that have a legal or similarly significant effect on you. The AI models generate text because you ask them to. They are not used to evaluate you.

## 12. Changes to this policy

We will publish any new version at {{site_url}} with its effective date. When a new version takes effect, the app asks you to accept it the next time you use the service, and we record your acceptance.

## 13. Contact

- {{operator_name}}
- {{operator_address}}
- Privacy and data requests: {{privacy_email}}
- General contact: {{contact_email}}
