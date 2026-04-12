use axum::extract::State;
use axum::response::IntoResponse;

use crate::AppState;
use crate::error::ProblemDetails;

/// Free discovery endpoint: returns valid filter values for search and stream parameters.
pub async fn meta(State(state): State<AppState>) -> Result<impl IntoResponse, ProblemDetails> {
    let (sources, topics, regions) =
        tokio::try_join!(get_sources(&state), get_topics(&state), get_regions(&state),)?;

    Ok(axum::Json(serde_json::json!({
        "sources": sources,
        "topics": topics,
        "regions": regions,
    })))
}

async fn get_sources(state: &AppState) -> Result<serde_json::Value, ProblemDetails> {
    let sources = tremolo_core::sources::get_enabled_sources(&state.pool).await.map_err(|e| {
        tracing::error!(error = %e, "failed to fetch sources");
        ProblemDetails::internal("failed to fetch sources")
    })?;

    Ok(serde_json::json!(
        sources
            .into_iter()
            .map(|s| serde_json::json!({
                "id": s.id,
                "name": s.name,
                "region": s.region,
            }))
            .collect::<Vec<_>>()
    ))
}

async fn get_topics(state: &AppState) -> Result<Vec<String>, ProblemDetails> {
    tremolo_core::queries::get_distinct_topics(&state.pool).await.map_err(|e| {
        tracing::error!(error = %e, "failed to fetch topics");
        ProblemDetails::internal("failed to fetch topics")
    })
}

async fn get_regions(state: &AppState) -> Result<Vec<String>, ProblemDetails> {
    tremolo_core::queries::get_distinct_regions(&state.pool).await.map_err(|e| {
        tracing::error!(error = %e, "failed to fetch regions");
        ProblemDetails::internal("failed to fetch regions")
    })
}
