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

pub async fn search_articles(
    pool: &PgPool,
    query: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<ArticleHeadline>, sqlx::Error> {
    let limit = limit.clamp(1, 100);
    let offset = offset.max(0);

    sqlx::query_as::<_, ArticleHeadline>(
        r#"
        WITH q AS (SELECT plainto_tsquery('english', $1) AS tsq)
        SELECT a.id, a.title, a.source_id, a.topics, a.region, a.published_at
        FROM articles a, q
        WHERE a.tsv @@ q.tsq
        ORDER BY ts_rank(a.tsv, q.tsq) DESC
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(query)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}
