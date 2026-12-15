-- Baseline Module 1 schema (idempotent for upgrading pre-Diesel databases).

CREATE TABLE IF NOT EXISTS project (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS session (
    id          TEXT PRIMARY KEY,
    project_id  TEXT NOT NULL,
    name        TEXT NOT NULL,
    date_start  TEXT,
    date_end    TEXT,
    status      TEXT NOT NULL CHECK (status IN ('active', 'archived')) DEFAULT 'active',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS image (
    id                  TEXT PRIMARY KEY,
    session_id          TEXT NOT NULL REFERENCES session(id),
    file_path           TEXT NOT NULL UNIQUE,
    location_lat        REAL,
    location_lon        REAL,
    captured_at         TEXT,
    gps_altitude_m      REAL,
    width               INTEGER,
    height              INTEGER,
    format              TEXT,
    make                TEXT,
    camera_model        TEXT,
    source_path         TEXT,
    content_hash        TEXT,
    file_size           INTEGER,
    raw_sibling_id      TEXT,
    analysis_ready      INTEGER,
    blur_score          REAL,
    is_blurry           INTEGER,
    heading_deg         REAL,
    exposure_status     TEXT,
    focal_length_mm     REAL,
    focal_length_35mm   INTEGER,
    relative_altitude_m REAL,
    gsd_m               REAL,
    gsd_source          TEXT,
    heading_checked     INTEGER
);

CREATE INDEX IF NOT EXISTS idx_image_content_hash ON image(content_hash);

CREATE TABLE IF NOT EXISTS blur_queue (
    image_id   TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    queued_at  TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_blur_queue_session ON blur_queue(session_id);

CREATE TABLE IF NOT EXISTS blur_finalize_queue (
    session_id TEXT PRIMARY KEY,
    queued_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS schema_migration (
    name TEXT PRIMARY KEY
);

CREATE TABLE IF NOT EXISTS drone_profile (
    id           TEXT PRIMARY KEY,
    make_key     TEXT NOT NULL,
    model_key    TEXT NOT NULL,
    firmware_key TEXT NOT NULL DEFAULT '',
    make         TEXT NOT NULL,
    model        TEXT NOT NULL,
    firmware     TEXT,
    recipe_yaml  TEXT NOT NULL,
    source       TEXT NOT NULL DEFAULT 'user',
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    UNIQUE (make_key, model_key, firmware_key)
);

CREATE TABLE IF NOT EXISTS drone_contribution (
    id               TEXT PRIMARY KEY,
    profile_id       TEXT NOT NULL,
    payload_yaml     TEXT NOT NULL,
    contributor_kind TEXT NOT NULL DEFAULT 'anonymous',
    contributor_name TEXT,
    status           TEXT NOT NULL DEFAULT 'queued',
    created_at       TEXT NOT NULL
);
