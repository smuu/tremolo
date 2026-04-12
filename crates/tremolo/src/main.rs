use std::sync::Arc;

use tokio::sync::watch;
use tracing_subscriber::EnvFilter;
use tremolo_core::Metrics;
use tremolo_core::config::Mode;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_env_filter(EnvFilter::from_default_env()).json().init();

    let config = tremolo_core::config::TremoloConfig::from_env()?;
    tracing::info!(mode = %config.mode, "tremolo starting");

    let pool = tremolo_core::create_pool(&config.database_url).await?;
    tremolo_core::run_migrations(&pool).await?;
    tracing::info!("database ready");

    let metrics = Arc::new(Metrics::default());
    let (shutdown_tx, shutdown_rx) = watch::channel(());

    // Spawn signal listener: handles both SIGINT (ctrl+c) and SIGTERM (container stop)
    let shutdown_trigger = shutdown_tx.clone();
    tokio::spawn(async move {
        let sigterm = async {
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("failed to register SIGTERM handler")
                .recv()
                .await;
        };

        tokio::select! {
            result = tokio::signal::ctrl_c() => {
                match result {
                    Ok(()) => tracing::info!("SIGINT received, initiating graceful shutdown"),
                    Err(e) => tracing::error!(error = %e, "ctrl+c listener failed"),
                }
            }
            _ = sigterm => {
                tracing::info!("SIGTERM received, initiating graceful shutdown");
            }
        }

        let _ = shutdown_trigger.send(());
    });

    if config.demo {
        let demo_pool = pool.clone();
        let demo_shutdown = shutdown_rx.clone();
        let demo_metrics = metrics.clone();
        tokio::spawn(async move {
            if let Err(e) =
                tremolo_aggregator::demo::run(demo_pool, demo_metrics, demo_shutdown).await
            {
                tracing::error!(error = %e, "demo generator failed");
            }
        });
        tracing::info!("demo mode enabled: fake headlines every ~10s");
    }

    match config.mode {
        Mode::All => {
            tracing::info!("running aggregator + server");
            let agg_pool = pool.clone();
            let agg_shutdown = shutdown_rx.clone();
            let agg_metrics = metrics.clone();
            let server_shutdown = shutdown_rx.clone();
            let server_metrics = metrics.clone();

            let agg_handle = tokio::spawn(async move {
                if let Err(e) =
                    tremolo_aggregator::run_with_shutdown(agg_pool, agg_metrics, agg_shutdown).await
                {
                    tracing::error!(error = %e, "aggregator failed");
                }
            });
            let server_handle = tokio::spawn(async move {
                if let Err(e) = tremolo_server::serve_with_shutdown(
                    pool,
                    &config,
                    server_metrics,
                    server_shutdown,
                )
                .await
                {
                    tracing::error!(error = %e, "server failed");
                }
            });

            tokio::select! {
                _ = agg_handle => tracing::info!("aggregator stopped"),
                _ = server_handle => tracing::info!("server stopped"),
            }
        }
        Mode::Aggregator => {
            tracing::info!("running aggregator only");
            tremolo_aggregator::run_with_shutdown(pool, metrics, shutdown_rx).await?;
        }
        Mode::Server => {
            tracing::info!("running server only");
            tremolo_server::serve_with_shutdown(pool, &config, metrics, shutdown_rx).await?;
        }
    }

    tracing::info!("tremolo stopped");
    Ok(())
}
