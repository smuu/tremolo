use sqlx::PgPool;

use crate::models::Source;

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
