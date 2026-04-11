CREATE TABLE IF NOT EXISTS sources (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    feed_url        TEXT NOT NULL,
    region          TEXT,
    default_topics  TEXT[] DEFAULT '{}',
    poll_interval_s INTEGER NOT NULL DEFAULT 300 CHECK (poll_interval_s >= 10),
    enabled         BOOLEAN NOT NULL DEFAULT true,
    last_polled_at  TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
