CREATE TABLE users (
    id               TEXT PRIMARY KEY,
    email            TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash    TEXT NOT NULL,
    marketing_opt_in INTEGER NOT NULL DEFAULT 0,
    created_at       TEXT NOT NULL,
    last_seen_at     TEXT NOT NULL
);

-- Append-only record of what each person agreed to, and when.
CREATE TABLE consents (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind       TEXT NOT NULL CHECK (kind IN ('terms', 'privacy', 'age', 'marketing')),
    version    TEXT NOT NULL,
    granted    INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX consents_user ON consents(user_id);

CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL
);
CREATE INDEX sessions_user ON sessions(user_id);

CREATE TABLE providers (
    id              TEXT PRIMARY KEY,
    user_id         TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('anthropic', 'openai', 'demo')),
    base_url        TEXT NOT NULL,
    api_key         BLOB,
    key_hint        TEXT,
    max_concurrency INTEGER NOT NULL DEFAULT 4,
    created_at      TEXT NOT NULL
);
CREATE INDEX providers_user ON providers(user_id);

CREATE TABLE models (
    id          TEXT PRIMARY KEY,
    provider_id TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    model       TEXT NOT NULL,
    label       TEXT NOT NULL,
    effort      TEXT NOT NULL DEFAULT 'default',
    enabled     INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT NOT NULL
);
CREATE INDEX models_provider ON models(provider_id);

CREATE TABLE papers (
    id         TEXT PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title      TEXT NOT NULL,
    thesis     TEXT NOT NULL,
    status     TEXT NOT NULL DEFAULT 'empty' CHECK (status IN ('empty', 'running', 'ready', 'failed')),
    head_seq   INTEGER NOT NULL DEFAULT 0,
    final_seq  INTEGER,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX papers_user ON papers(user_id, updated_at);

-- Everyone who has written into a paper. idx is what attribution spans refer to.
CREATE TABLE authors (
    paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    idx      INTEGER NOT NULL,
    kind     TEXT NOT NULL CHECK (kind IN ('system', 'human', 'agent')),
    label    TEXT NOT NULL,
    model    TEXT,
    PRIMARY KEY (paper_id, idx),
    UNIQUE (paper_id, kind, label)
);

-- Full snapshots. spans is JSON [[author_idx, utf16_len], ...] covering tex.
CREATE TABLE versions (
    paper_id   TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    seq        INTEGER NOT NULL,
    author     INTEGER NOT NULL,
    message    TEXT NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('template', 'agent', 'human', 'restore')),
    run_id     TEXT,
    tex        TEXT NOT NULL,
    bib        TEXT NOT NULL,
    spans      TEXT NOT NULL,
    words      INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    rev        INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (paper_id, seq)
);

CREATE TABLE runs (
    id               TEXT PRIMARY KEY,
    paper_id         TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    kind             TEXT NOT NULL CHECK (kind IN ('write', 'iterate')),
    config           TEXT NOT NULL,
    status           TEXT NOT NULL DEFAULT 'queued'
                     CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'cancelled')),
    phase            TEXT,
    error            TEXT,
    input_tokens     INTEGER NOT NULL DEFAULT 0,
    output_tokens    INTEGER NOT NULL DEFAULT 0,
    cancel_requested INTEGER NOT NULL DEFAULT 0,
    worker           TEXT,
    heartbeat_at     TEXT,
    created_at       TEXT NOT NULL,
    started_at       TEXT,
    finished_at      TEXT
);
CREATE UNIQUE INDEX runs_one_active ON runs(paper_id) WHERE status IN ('queued', 'running');
CREATE INDEX runs_queue ON runs(status, created_at);
CREATE INDEX runs_paper ON runs(paper_id, created_at);

-- Append-only progress log; the event stream replays from it.
CREATE TABLE events (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    run_id   TEXT NOT NULL,
    ts       TEXT NOT NULL,
    kind     TEXT NOT NULL,
    author   INTEGER,
    data     TEXT NOT NULL
);
CREATE INDEX events_paper ON events(paper_id, id);

-- The shared blackboard: what the models thought, argued and decided.
CREATE TABLE notes (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    paper_id   TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    run_id     TEXT NOT NULL,
    kind       TEXT NOT NULL,
    author     INTEGER NOT NULL,
    section    TEXT,
    content    TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX notes_paper ON notes(paper_id, id);

-- Bibliographic records returned by the scholarly indexes. data is JSON.
CREATE TABLE sources (
    paper_id   TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    key        TEXT NOT NULL,
    data       TEXT NOT NULL,
    finding    TEXT,
    created_at TEXT NOT NULL,
    PRIMARY KEY (paper_id, key)
);
