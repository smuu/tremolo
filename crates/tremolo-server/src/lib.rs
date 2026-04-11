pub mod error;
pub mod payments;
pub mod routes;

use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use sqlx::PgPool;

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub payments: Option<Arc<PaymentState>>,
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

    Router::new().route("/health", get(routes::health::health)).nest("/v1", v1).with_state(state)
}

/// Start the API server on the given address.
pub async fn serve(
    pool: PgPool,
    config: &tremolo_core::config::TremoloConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let payment_state = payments::init_payments(config)
        .map(|(handler, store)| Arc::new(PaymentState { handler, store }));

    let state = AppState { pool, payments: payment_state };

    let app = router(state);

    let addr = std::env::var("TREMOLO_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(addr = %addr, "tremolo-server listening");

    axum::serve(listener, app).await?;
    Ok(())
}
