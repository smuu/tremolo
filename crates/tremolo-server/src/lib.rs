pub mod error;
pub mod middleware;
pub mod payments;
pub mod query_helpers;
pub mod routes;

use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use sqlx::PgPool;
use tokio::sync::watch;
use tremolo_core::Metrics;
use tremolo_core::config::Pricing;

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
    pub pricing: Pricing,
}

/// Payment-related state, present only when MPP is configured.
pub struct PaymentState {
    pub handler: payments::PaymentHandler,
    pub store: Arc<mpp::server::SessionChannelStore>,
}

/// Build the public API router (external-facing).
///
pub fn router(state: AppState) -> Router {
    let v1 = Router::new()
        .route("/headlines/stream", get(routes::stream::stream_headlines))
        .route("/headlines/search", get(routes::search::search))
        .route("/articles/{id}", get(routes::articles::get_article))
        .route("/meta", get(routes::meta::meta));

    Router::new()
        .route("/.well-known/payment", get(routes::well_known::payment_info))
        .nest("/v1", v1)
        .layer(axum::middleware::from_fn(middleware::request_id))
        .with_state(state)
}

/// Build the internal router (operational endpoints, not publicly routed).
pub fn internal_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(routes::health::healthz))
        .route("/livez", get(routes::health::livez))
        .route("/readyz", get(routes::health::readyz))
        .route("/metrics", get(routes::metrics::metrics))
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

    let state = AppState {
        pool,
        payments: payment_state,
        metrics,
        network,
        pricing: config.pricing.clone(),
    };

    let payments_configured = state.payments.is_some();

    let app = router(state.clone());
    let internal_app = internal_router(state);

    let listener = tokio::net::TcpListener::bind(&config.listen_addr).await?;
    tracing::info!(addr = %config.listen_addr, "public API listening");

    let internal_listener = tokio::net::TcpListener::bind(&config.internal_addr).await?;
    tracing::info!(addr = %config.internal_addr, "internal endpoints listening");

    let mut internal_shutdown = shutdown_rx.clone();
    let internal_handle = tokio::spawn(async move {
        axum::serve(internal_listener, internal_app)
            .with_graceful_shutdown(async move {
                let _ = internal_shutdown.changed().await;
            })
            .await
    });

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.changed().await;
            tracing::info!("server received shutdown signal, draining connections");
        })
        .await?;

    // Wait for internal server to finish too.
    let _ = internal_handle.await;

    // After the HTTP server has drained all connections, attempt cooperative
    // cleanup of any open payment channels.
    //
    // Limitation: the mpp `ChannelStore` trait does not expose a method to
    // enumerate all channels, so we cannot iterate and send cooperative close
    // requests on-chain. Channels whose SSE streams were still open when
    // SIGTERM arrived will be left in the in-memory store, which is discarded
    // on process exit. Clients will time out and may need to re-open channels
    // after the server restarts.
    //
    // TODO: once mpp exposes a `list_channels` method on `ChannelStore`, use
    // it here to close each open (non-finalized) channel cooperatively before
    // the process exits.
    if payments_configured {
        tracing::warn!(
            "graceful shutdown: open payment channels cannot be cooperatively closed \
             because the mpp ChannelStore trait does not expose a list method; \
             in-memory channel state will be discarded on exit"
        );
    }

    tracing::info!("server stopped");
    Ok(())
}
