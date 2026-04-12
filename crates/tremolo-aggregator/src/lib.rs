pub mod classifier;
pub mod demo;
pub mod fetcher;
pub mod scheduler;

use std::sync::Arc;

use tokio::sync::watch;
use tremolo_core::{Metrics, PgPool};

/// Run the aggregator with a new shutdown channel and default metrics.
pub async fn run(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let (_shutdown_tx, shutdown_rx) = watch::channel(());
    run_with_shutdown(pool, Arc::new(Metrics::default()), shutdown_rx).await
}

/// Run the aggregator with shared metrics and an externally provided shutdown channel.
pub async fn run_with_shutdown(
    pool: PgPool,
    metrics: Arc<Metrics>,
    shutdown_rx: watch::Receiver<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    let sources = tremolo_core::sources::get_enabled_sources(&pool).await?;
    tracing::info!(count = sources.len(), "aggregator loaded sources");

    if sources.is_empty() {
        tracing::warn!("no enabled sources found, nothing to poll");
        return Ok(());
    }

    scheduler::run(pool, sources, metrics, shutdown_rx).await?;
    Ok(())
}
