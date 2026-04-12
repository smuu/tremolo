use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::AppState;

/// Liveness probe: always returns 200 if the process is running.
///
/// Kubernetes uses this to detect deadlocked processes.
pub async fn livez() -> impl IntoResponse {
    (StatusCode::OK, axum::Json(serde_json::json!({ "status": "alive" })))
}

/// Readiness probe: returns 200 only when the DB is reachable.
///
/// Kubernetes uses this to decide whether to route traffic.
pub async fn readyz(State(state): State<AppState>) -> impl IntoResponse {
    match tremolo_core::health_check(&state.pool).await {
        Ok(()) => {
            (StatusCode::OK, axum::Json(serde_json::json!({ "status": "ready" }))).into_response()
        }
        Err(e) => {
            tracing::warn!(error = %e, "readyz check failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(
                    serde_json::json!({ "status": "not_ready", "reason": "database unavailable" }),
                ),
            )
                .into_response()
        }
    }
}

/// Detailed health check: DB connectivity, feed freshness per source, MPP status, metrics.
///
/// Unlike `/livez` (process alive) and `/readyz` (can serve traffic), this endpoint
/// provides full operational detail for monitoring dashboards and on-call diagnostics.
pub async fn healthz(State(state): State<AppState>) -> impl IntoResponse {
    // A successful freshness query proves DB connectivity, so no separate health_check needed.
    let (db_ok, sources) = match tremolo_core::sources::get_source_freshness(&state.pool).await {
        Ok(s) => (true, s),
        Err(e) => {
            tracing::warn!(error = %e, "failed to query source freshness");
            (false, vec![])
        }
    };

    let mpp_status = if state.payments.is_some() { "configured" } else { "free_mode" };

    let metrics = state.metrics.snapshot();

    let status = if db_ok { "ok" } else { "degraded" };
    let http_status = if db_ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };

    (
        http_status,
        axum::Json(serde_json::json!({
            "status": status,
            "database": if db_ok { "connected" } else { "unavailable" },
            "payments": mpp_status,
            "sources": sources,
            "metrics": metrics,
        })),
    )
        .into_response()
}
