use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::models::{Article, ArticleHeadline};

#[must_use = "returns false if article was deduplicated (url_hash conflict)"]
pub async fn insert_article(pool: &PgPool, article: &Article) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        r#"
        INSERT INTO articles (id, source_id, title, body, body_type, url, url_hash, topics, region, published_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        ON CONFLICT (url_hash) DO NOTHING
        "#,
    )
    .bind(&article.id)
    .bind(&article.source_id)
    .bind(&article.title)
    .bind(&article.body)
    .bind(&article.body_type)
    .bind(&article.url)
    .bind(&article.url_hash)
    .bind(&article.topics)
    .bind(&article.region)
    .bind(article.published_at)
    .execute(pool)
    .await?;

    Ok(result.rows_affected() > 0)
}

pub async fn get_article_by_id(pool: &PgPool, id: &str) -> Result<Option<Article>, sqlx::Error> {
    sqlx::query_as::<_, Article>(
        r#"
        SELECT id, source_id, title, body, body_type, url, url_hash, topics, region, published_at, ingested_at
        FROM articles
        WHERE id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// Search parameters for full-text headline search.
#[derive(Debug, Default)]
pub struct SearchParams<'a> {
    pub query: &'a str,
    pub topics: Option<&'a [String]>,
    pub region: Option<&'a str>,
    pub sources: Option<&'a [String]>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub limit: i64,
    pub offset: i64,
}

pub async fn search_articles(
    pool: &PgPool,
    params: &SearchParams<'_>,
) -> Result<Vec<ArticleHeadline>, sqlx::Error> {
    let limit = params.limit.clamp(1, 100);
    let offset = params.offset.max(0);

    sqlx::query_as::<_, ArticleHeadline>(
        r#"
        WITH q AS (SELECT plainto_tsquery('english', $1) AS tsq)
        SELECT a.id, a.title, a.source_id, a.topics, a.region, a.published_at
        FROM articles a, q
        WHERE a.tsv @@ q.tsq
          AND ($4::text[] IS NULL OR a.topics && $4)
          AND ($5::text IS NULL OR a.region = $5)
          AND ($6::text[] IS NULL OR a.source_id = ANY($6))
          AND ($7::timestamptz IS NULL OR a.published_at >= $7)
          AND ($8::timestamptz IS NULL OR a.published_at <= $8)
        ORDER BY ts_rank(a.tsv, q.tsq) DESC
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(params.query)
    .bind(limit)
    .bind(offset)
    .bind(params.topics)
    .bind(params.region)
    .bind(params.sources)
    .bind(params.from)
    .bind(params.to)
    .fetch_all(pool)
    .await
}

/// Get a single headline by ID (lightweight projection).
pub async fn get_headline_by_id(
    pool: &PgPool,
    id: &str,
) -> Result<Option<ArticleHeadline>, sqlx::Error> {
    sqlx::query_as::<_, ArticleHeadline>(
        r#"
        SELECT id, title, source_id, topics, region, published_at
        FROM articles
        WHERE id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}
