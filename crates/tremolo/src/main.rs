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
            // Phase 5: spawn both components
        }
        Mode::Aggregator => {
            tracing::info!("running aggregator only");
        }
        Mode::Server => {
            tracing::info!("running server only");
        }
    }

    Ok(())
}
