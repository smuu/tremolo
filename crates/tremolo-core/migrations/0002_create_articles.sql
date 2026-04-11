CREATE TABLE IF NOT EXISTS articles (
    id              TEXT PRIMARY KEY,
    source_id       TEXT NOT NULL REFERENCES sources(id),
    title           TEXT NOT NULL,
    body            TEXT,
    body_type       TEXT DEFAULT 'summary' CHECK (body_type IN ('summary', 'full')),
    url             TEXT NOT NULL,
    url_hash        TEXT NOT NULL UNIQUE,
    topics          TEXT[] DEFAULT '{}',
    region          TEXT,
    published_at    TIMESTAMPTZ NOT NULL,
    ingested_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    tsv             TSVECTOR GENERATED ALWAYS AS (
        setweight(to_tsvector('english', coalesce(title, '')), 'A') ||
        setweight(to_tsvector('english', coalesce(body, '')), 'B')
    ) STORED
);

CREATE INDEX IF NOT EXISTS idx_articles_tsv ON articles USING GIN(tsv);
CREATE INDEX IF NOT EXISTS idx_articles_topics ON articles USING GIN(topics);
CREATE INDEX IF NOT EXISTS idx_articles_published ON articles(published_at DESC);
CREATE INDEX IF NOT EXISTS idx_articles_source ON articles(source_id, published_at DESC);
CREATE INDEX IF NOT EXISTS idx_articles_region ON articles(region, published_at DESC);

-- Real-time SSE notification trigger
CREATE OR REPLACE FUNCTION notify_new_article() RETURNS trigger AS $$
BEGIN
    PERFORM pg_notify('new_article', NEW.id);
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER article_insert_notify
    AFTER INSERT ON articles
    FOR EACH ROW EXECUTE FUNCTION notify_new_article();
