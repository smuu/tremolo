use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;

use crate::models::Source;

pub async fn update_last_polled_at(pool: &PgPool, source_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE sources SET last_polled_at = now() WHERE id = $1")
        .bind(source_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_enabled_sources(pool: &PgPool) -> Result<Vec<Source>, sqlx::Error> {
    sqlx::query_as::<_, Source>(
        r#"
        SELECT id, name, feed_url, region, default_topics, poll_interval_s, enabled, last_polled_at, created_at
        FROM sources
        WHERE enabled = true
        ORDER BY id
        "#,
    )
    .fetch_all(pool)
    .await
}

/// Lightweight projection for health check: source name + last poll time.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SourceFreshness {
    pub id: String,
    pub name: String,
    pub last_polled_at: Option<DateTime<Utc>>,
    pub poll_interval_s: i32,
}

/// Get freshness info for all enabled sources.
pub async fn get_source_freshness(pool: &PgPool) -> Result<Vec<SourceFreshness>, sqlx::Error> {
    sqlx::query_as::<_, SourceFreshness>(
        r#"
        SELECT id, name, last_polled_at, poll_interval_s
        FROM sources
        WHERE enabled = true
        ORDER BY id
        "#,
    )
    .fetch_all(pool)
    .await
}
