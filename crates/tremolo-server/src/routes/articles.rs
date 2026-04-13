use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};

use crate::AppState;
use crate::error::ProblemDetails;
use crate::payments;

pub async fn get_article(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, ProblemDetails> {
    let result = payments::charge_or_free(
        &state.payments,
        &headers,
        &state.pricing.article_charge,
        "Full article content",
        || fetch_article(&state, &id),
    )
    .await?;

    if result.status().is_success() {
        state.metrics.record_served(&state.metrics.articles_served, state.payments.is_some());
    }

    Ok(result)
}

async fn fetch_article(state: &AppState, id: &str) -> Result<Response, ProblemDetails> {
    let article = tremolo_core::queries::get_article_by_id(&state.pool, id).await.map_err(|e| {
        tracing::error!(error = %e, article_id = %id, "article fetch failed");
        ProblemDetails::internal("failed to fetch article")
    })?;

    match article {
        Some(a) => Ok(axum::Json(serde_json::json!({ "data": a })).into_response()),
        None => Err(ProblemDetails::not_found("article not found")),
    }
}
