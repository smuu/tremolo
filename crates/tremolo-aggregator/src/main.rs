use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_env_filter(EnvFilter::from_default_env()).json().init();

    let config = tremolo_core::config::TremoloConfig::from_env()?;
    tracing::info!("tremolo-aggregator starting");

    let pool = tremolo_core::create_pool(&config.database_url).await?;
    tracing::info!("database connected");

    let sources = tremolo_core::sources::get_enabled_sources(&pool).await?;
    tracing::info!(count = sources.len(), "loaded sources");

    // Phase 2: start scheduler loop here
    Ok(())
}
