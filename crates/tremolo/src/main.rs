use tracing_subscriber::EnvFilter;
use tremolo_core::config::Mode;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_env_filter(EnvFilter::from_default_env()).json().init();

    let config = tremolo_core::config::TremoloConfig::from_env()?;
    tracing::info!(mode = ?config.mode, "tremolo starting");

    let pool = tremolo_core::create_pool(&config.database_url).await?;
    tremolo_core::run_migrations(&pool).await?;
    tracing::info!("database ready");

    match config.mode {
        Mode::All => {
            tracing::info!("running aggregator + server");
            let agg_pool = pool.clone();
            let server_pool = pool;
            let agg_handle = tokio::spawn(async move {
                if let Err(e) = tremolo_aggregator::run(agg_pool).await {
                    tracing::error!(error = %e, "aggregator failed");
                }
            });
            let server_handle = tokio::spawn(async move {
                if let Err(e) = tremolo_server::serve(server_pool, &config).await {
                    tracing::error!(error = %e, "server failed");
                }
            });
            tokio::select! {
                _ = agg_handle => tracing::warn!("aggregator exited"),
                _ = server_handle => tracing::warn!("server exited"),
            }
        }
        Mode::Aggregator => {
            tracing::info!("running aggregator only");
            tremolo_aggregator::run(pool).await?;
        }
        Mode::Server => {
            tracing::info!("running server only");
            tremolo_server::serve(pool, &config).await?;
        }
    }

    Ok(())
}
