use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_env_filter(EnvFilter::from_default_env()).json().init();

    let config = tremolo_core::config::TremoloConfig::from_env()?;
    tracing::info!("tremolo-server starting");

    let _pool = tremolo_core::create_pool(&config.database_url).await?;
    tracing::info!("database connected");

    // Phase 3: start Axum server here
    Ok(())
}
