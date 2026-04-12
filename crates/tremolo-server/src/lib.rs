pub mod error;
pub mod middleware;
pub mod payments;
pub mod routes;

use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use sqlx::PgPool;
use tokio::sync::watch;
use tremolo_core::Metrics;

/// Network configuration exposed to route handlers (e.g. service discovery).
#[derive(Clone)]
pub struct NetworkConfig {
    pub rpc_url: String,
    pub chain_id: u64,
}

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub payments: Option<Arc<PaymentState>>,
    pub metrics: Arc<Metrics>,
    pub network: NetworkConfig,
}

/// Payment-related state, present only when MPP is configured.
pub struct PaymentState {
    pub handler: payments::PaymentHandler,
    pub store: Arc<mpp::server::SessionChannelStore>,
}

/// Build the Axum router for the API server.
pub fn router(state: AppState) -> Router {
    let v1 = Router::new()
        .route("/headlines/stream", get(routes::stream::stream_headlines))
        .route("/headlines/search", get(routes::search::search))
        .route("/articles/{id}", get(routes::articles::get_article));

    Router::new()
        .route("/healthz", get(routes::health::healthz))
        .route("/livez", get(routes::health::livez))
        .route("/readyz", get(routes::health::readyz))
        .route("/metrics", get(routes::metrics::metrics))
        .route("/.well-known/payment", get(routes::well_known::payment_info))
        .nest("/v1", v1)
        .layer(axum::middleware::from_fn(middleware::request_id))
        .with_state(state)
}

/// Start the API server (standalone, no external shutdown).
pub async fn serve(
    pool: PgPool,
    config: &tremolo_core::config::TremoloConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let (_tx, rx) = watch::channel(());
    serve_with_shutdown(pool, config, Arc::new(Metrics::default()), rx).await
}

/// Start the API server with shared metrics and an externally provided shutdown signal.
pub async fn serve_with_shutdown(
    pool: PgPool,
    config: &tremolo_core::config::TremoloConfig,
    metrics: Arc<Metrics>,
    mut shutdown_rx: watch::Receiver<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    let payment_state = payments::init_payments(config)
        .map(|(handler, store)| Arc::new(PaymentState { handler, store }));

    let network = NetworkConfig { rpc_url: config.rpc_url.clone(), chain_id: config.chain_id };

    let state = AppState { pool, payments: payment_state, metrics, network };

    let app = router(state);

    let listener = tokio::net::TcpListener::bind(&config.listen_addr).await?;
    tracing::info!(addr = %config.listen_addr, "tremolo-server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.changed().await;
            tracing::info!("server received shutdown signal, draining connections");
        })
        .await?;

    tracing::info!("server stopped");
    Ok(())
}
