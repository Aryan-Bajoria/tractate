# Security design

How Tractate protects accounts, API keys and the machine it runs on, and where those protections stop. This describes
the design; it is not a policy for reporting vulnerabilities.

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
