use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_env_filter(EnvFilter::from_default_env()).json().init();

    let config = tremolo_core::config::TremoloConfig::from_env()?;
    tracing::info!("tremolo-aggregator starting");

    let pool = tremolo_core::create_pool(&config.database_url).await?;
    tremolo_core::run_migrations(&pool).await?;
    tracing::info!("database connected, migrations applied");

    let sources = tremolo_core::sources::get_enabled_sources(&pool).await?;
    tracing::info!(count = sources.len(), "loaded sources");

    if sources.is_empty() {
        tracing::warn!("no enabled sources found, nothing to poll");
        return Ok(());
    }

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(());

    tokio::spawn(async move {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "ctrl+c listener failed");
        } else {
            tracing::info!("ctrl+c received, initiating shutdown");
        }
        let _ = shutdown_tx.send(());
    });

    let metrics = std::sync::Arc::new(tremolo_core::Metrics::default());
    tremolo_aggregator::scheduler::run(pool, sources, metrics, shutdown_rx).await?;

    tracing::info!("tremolo-aggregator stopped");
    Ok(())
}
