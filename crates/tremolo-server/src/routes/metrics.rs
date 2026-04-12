use axum::extract::State;
use axum::response::IntoResponse;

use crate::AppState;

/// Expose basic application counters as JSON.
pub async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    axum::Json(state.metrics.snapshot())
}
