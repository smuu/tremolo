use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tremolo_core::models::Source;
use tremolo_core::{Metrics, PgPool};

use crate::fetcher;

/// Run polling loops for all enabled sources until shutdown is signaled.
///
/// Spawns one task per source, each with an independent interval matching
/// `source.poll_interval_s`. A shared `reqwest::Client` is reused across
/// all tasks.
pub async fn run(
    pool: PgPool,
    sources: Vec<Source>,
    metrics: Arc<Metrics>,
    mut shutdown: watch::Receiver<()>,
) -> Result<(), reqwest::Error> {
    let client = fetcher::build_http_client()?;

    let handles: Vec<_> = sources
        .into_iter()
        .map(|source| {
            let pool = pool.clone();
            let client = client.clone();
            let shutdown = shutdown.clone();
            let metrics = metrics.clone();
            tokio::spawn(poll_source(pool, client, source, metrics, shutdown))
        })
        .collect();

    let _ = shutdown.changed().await;
    tracing::info!("shutdown signal received, waiting for poll tasks to finish");

    for handle in handles {
        if let Err(e) = handle.await {
            tracing::error!(error = %e, "poll task panicked");
        }
    }

    Ok(())
}

async fn poll_source(
    pool: PgPool,
    client: reqwest::Client,
    source: Source,
    metrics: Arc<Metrics>,
    mut shutdown: watch::Receiver<()>,
) {
    let mut interval =
        tokio::time::interval(Duration::from_secs(source.poll_interval_s.max(10) as u64));
    let mut consecutive_failures: u32 = 0;

    loop {
        tokio::select! {
            _ = interval.tick() => {}
            _ = shutdown.changed() => {
                tracing::info!(source = source.name, "shutting down poll loop");
                return;
            }
        }

        match fetcher::fetch_and_parse(&client, &source).await {
            Ok(articles) => {
                consecutive_failures = 0;
                let mut inserted = 0u64;

                for article in &articles {
                    match tremolo_core::queries::insert_article(&pool, article).await {
                        Ok(true) => {
                            inserted += 1;
                            metrics
                                .articles_ingested
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        Ok(false) => {} // deduplicated
                        Err(e) => {
                            tracing::warn!(
                                source = source.name,
                                article_url = article.url,
                                error = %e,
                                "failed to insert article, skipping"
                            );
                        }
                    }
                }

                tracing::info!(
                    source = source.name,
                    new = inserted,
                    skipped = articles.len() as u64 - inserted,
                    "poll complete"
                );

                if let Err(e) =
                    tremolo_core::sources::update_last_polled_at(&pool, &source.id).await
                {
                    tracing::warn!(
                        source = source.name,
                        error = %e,
                        "failed to update last_polled_at"
                    );
                }
            }
            Err(e) => {
                consecutive_failures += 1;
                let backoff_secs = compute_backoff(source.poll_interval_s, consecutive_failures);

                tracing::warn!(
                    source = source.name,
                    error = %e,
                    consecutive_failures,
                    backoff_secs,
                    "fetch failed, backing off"
                );

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                    _ = shutdown.changed() => {
                        tracing::info!(source = source.name, "shutting down during backoff");
                        return;
                    }
                }
            }
        }
    }
}

/// Compute exponential backoff: `poll_interval * 2^failures`, capped at 1 hour.
fn compute_backoff(poll_interval_s: i32, consecutive_failures: u32) -> u64 {
    let base = poll_interval_s.max(10) as u64;
    let multiplier = 1u64.checked_shl(consecutive_failures).unwrap_or(u64::MAX);
    base.saturating_mul(multiplier).min(3600)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_each_failure() {
        assert_eq!(compute_backoff(300, 0), 300);
        assert_eq!(compute_backoff(300, 1), 600);
        assert_eq!(compute_backoff(300, 2), 1200);
        assert_eq!(compute_backoff(300, 3), 2400);
    }

    #[test]
    fn backoff_caps_at_3600() {
        assert_eq!(compute_backoff(300, 4), 3600);
        assert_eq!(compute_backoff(300, 10), 3600);
    }

    #[test]
    fn backoff_handles_small_interval() {
        assert_eq!(compute_backoff(1, 0), 10); // min 10s
        assert_eq!(compute_backoff(1, 1), 20);
    }

    #[test]
    fn backoff_handles_overflow() {
        assert_eq!(compute_backoff(300, 64), 3600);
    }
}
