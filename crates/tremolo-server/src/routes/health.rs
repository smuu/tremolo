use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::AppState;

pub async fn health(State(state): State<AppState>) -> impl IntoResponse {
    match tremolo_core::health_check(&state.pool).await {
        Ok(()) => {
            (StatusCode::OK, axum::Json(serde_json::json!({ "status": "ok" }))).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "health check failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({ "status": "unhealthy" })),
            )
                .into_response()
        }
    }
}
