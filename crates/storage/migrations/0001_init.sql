-- Esquema v1. Todos os IDs são TEXT (UUIDv7); timestamps ISO-8601 UTC.
CREATE TABLE IF NOT EXISTS projects (
    id              TEXT PRIMARY KEY,
    path            TEXT NOT NULL UNIQUE,
    display_name    TEXT NOT NULL,
    repo_url        TEXT,
    repo_ref_kind   TEXT NOT NULL DEFAULT 'none',
    created_at      TEXT NOT NULL,
    last_indexed_at TEXT,
    snapshot_hash   TEXT,
    settings_json   TEXT NOT NULL DEFAULT '{"schema_version":1}'
);

CREATE TABLE IF NOT EXISTS snapshots (
    id             TEXT PRIMARY KEY,
    project_id     TEXT NOT NULL REFERENCES projects(id),
    hash           TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    stack_json     TEXT NOT NULL,
    commits_json   TEXT NOT NULL,
    run_hints_json TEXT NOT NULL,
    UNIQUE(project_id, hash)
);

CREATE TABLE IF NOT EXISTS file_entries (
    id          TEXT PRIMARY KEY,
    snapshot_id TEXT NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    language    TEXT,
    size_bytes  INTEGER NOT NULL,
    excerpt     TEXT,
    rank        INTEGER NOT NULL,
    included    INTEGER NOT NULL DEFAULT 0,
    blocked     INTEGER NOT NULL DEFAULT 0,
    reason_json TEXT
);

CREATE TABLE IF NOT EXISTS llm_profiles (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    provider_kind TEXT NOT NULL,
    base_url      TEXT,
    model         TEXT NOT NULL,
    key_alias     TEXT NOT NULL,
    max_tokens    INTEGER NOT NULL DEFAULT 4096,
    temperature   REAL NOT NULL DEFAULT 0.4,
    pricing_json  TEXT NOT NULL DEFAULT '{}',
    config_json   TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE IF NOT EXISTS prompt_templates (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    version       INTEGER NOT NULL,
    body          TEXT NOT NULL,
    schema_version TEXT NOT NULL,
    UNIQUE(name, version)
);

CREATE TABLE IF NOT EXISTS generations (
    id             TEXT PRIMARY KEY,
    snapshot_id    TEXT NOT NULL REFERENCES snapshots(id),
    profile_id     TEXT NOT NULL REFERENCES llm_profiles(id),
    prompt_name    TEXT NOT NULL,
    prompt_version INTEGER NOT NULL,
    voice          TEXT NOT NULL,
    language       TEXT NOT NULL,
    status         TEXT NOT NULL,
    request_json   TEXT,
    response_json  TEXT,
    input_tokens   INTEGER,
    output_tokens  INTEGER,
    cost_estimate  REAL,
    error_json     TEXT,
    created_at     TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS drafts (
    id            TEXT PRIMARY KEY,
    generation_id TEXT NOT NULL REFERENCES generations(id),
    hook          TEXT NOT NULL DEFAULT '',
    body          TEXT NOT NULL DEFAULT '',
    hashtags_json TEXT NOT NULL DEFAULT '[]',
    warnings_json TEXT NOT NULL DEFAULT '[]',
    status        TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS media_assets (
    id          TEXT PRIMARY KEY,
    snapshot_id TEXT NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
    draft_id    TEXT REFERENCES drafts(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    source_path TEXT,
    stored_path TEXT NOT NULL,
    sha256      TEXT NOT NULL,
    width       INTEGER NOT NULL,
    height      INTEGER NOT NULL,
    bytes       INTEGER NOT NULL,
    alt_text    TEXT NOT NULL DEFAULT '',
    is_cover    INTEGER NOT NULL DEFAULT 0,
    order_index INTEGER NOT NULL,
    approved    INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS capture_jobs (
    id          TEXT PRIMARY KEY,
    project_id  TEXT NOT NULL REFERENCES projects(id),
    run_command TEXT NOT NULL,
    url         TEXT NOT NULL,
    viewport    TEXT NOT NULL,
    status      TEXT NOT NULL,
    log_path    TEXT,
    started_at  TEXT,
    finished_at TEXT
);

CREATE TABLE IF NOT EXISTS accounts (
    id           TEXT PRIMARY KEY,
    platform     TEXT NOT NULL,
    display_name TEXT NOT NULL,
    author_urn   TEXT NOT NULL,
    token_alias  TEXT NOT NULL,
    scopes_json  TEXT NOT NULL,
    expires_at   TEXT,
    status       TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS publish_jobs (
    id              TEXT PRIMARY KEY,
    draft_id        TEXT NOT NULL REFERENCES drafts(id),
    account_id      TEXT NOT NULL REFERENCES accounts(id),
    mode            TEXT NOT NULL,
    visibility      TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    status          TEXT NOT NULL,
    attempts        INTEGER NOT NULL DEFAULT 0,
    browser_consent INTEGER NOT NULL DEFAULT 0,
    scheduled_at    TEXT,
    receipt_json    TEXT,
    error_json      TEXT,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_events (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    ts           TEXT NOT NULL,
    event_type   TEXT NOT NULL,
    details_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_file_entries_snapshot ON file_entries(snapshot_id);
CREATE INDEX IF NOT EXISTS idx_generations_snapshot  ON generations(snapshot_id);
CREATE INDEX IF NOT EXISTS idx_media_draft           ON media_assets(draft_id);
CREATE INDEX IF NOT EXISTS idx_jobs_status           ON publish_jobs(status);
