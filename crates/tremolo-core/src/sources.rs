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
