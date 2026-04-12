use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::AppState;
use crate::error::ProblemDetails;
use crate::payments;
use crate::query_helpers;

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
    pub topics: Option<String>,
    pub region: Option<String>,
    pub sources: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub async fn search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SearchQuery>,
) -> Result<Response, ProblemDetails> {
    let result = payments::charge_or_free(
        &state.payments,
        &headers,
        &state.pricing.search_charge,
        "Full-text headline search",
        || execute_search(&state, &query),
    )
    .await?;

    if result.status().is_success() {
        state.metrics.record_served(&state.metrics.searches_served, state.payments.is_some());
    }

    Ok(result)
}

async fn execute_search(state: &AppState, query: &SearchQuery) -> Result<Response, ProblemDetails> {
    let q = query
        .q
        .as_deref()
        .ok_or_else(|| ProblemDetails::bad_request("missing required parameter: q"))?;

    if q.is_empty() {
        return Err(ProblemDetails::bad_request("parameter q must not be empty"));
    }
    if q.len() > 500 {
        return Err(ProblemDetails::bad_request("parameter q must not exceed 500 characters"));
    }

    let topics = query_helpers::parse_csv(query.topics.as_deref());
    let sources = query_helpers::parse_csv(query.sources.as_deref());

    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).clamp(0, 10_000);

    let params = tremolo_core::SearchParams {
        query: q,
        topics: topics.as_deref(),
        region: query.region.as_deref(),
        sources: sources.as_deref(),
        from: query.from,
        to: query.to,
        limit,
        offset,
    };

    let results =
        tremolo_core::queries::search_articles(&state.pool, &params).await.map_err(|e| {
            tracing::error!(error = %e, "search query failed");
            ProblemDetails::internal("search failed")
        })?;

    Ok(axum::Json(serde_json::json!({
        "data": results,
        "meta": {
            "query": q,
            "limit": limit,
            "offset": offset,
            "count": results.len(),
        }
    }))
    .into_response())
}
