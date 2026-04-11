pub mod classifier;
pub mod fetcher;
pub mod scheduler;

use tremolo_core::PgPool;

/// Run the aggregator with a new shutdown channel.
///
/// Convenience wrapper for embedding in the unified binary.
pub async fn run(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let sources = tremolo_core::sources::get_enabled_sources(&pool).await?;
    tracing::info!(count = sources.len(), "aggregator loaded sources");

    if sources.is_empty() {
        tracing::warn!("no enabled sources found, nothing to poll");
        return Ok(());
    }

    let (_shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(());
    scheduler::run(pool, sources, shutdown_rx).await?;
    Ok(())
}
