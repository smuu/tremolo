use axum::extract::State;
use axum::response::IntoResponse;

use crate::AppState;
use crate::payments;

/// Service discovery endpoint for MPP-aware agents.
///
/// Returns pricing, supported payment methods, and endpoint descriptions.
pub async fn payment_info(State(state): State<AppState>) -> impl IntoResponse {
    let payments_enabled = state.payments.is_some();

    axum::Json(serde_json::json!({
        "version": "1.0",
        "service": "tremolo",
        "description": "Pay-per-use news wire for AI agents",
        "payments_enabled": payments_enabled,
        "network": {
            "name": "Tempo Moderato (testnet)",
            "chain_id": state.network.chain_id,
            "rpc_url": state.network.rpc_url,
            "currency": "pathUSD",
            "token_address": payments::PATHUSD,
        },
        "endpoints": [
            {
                "path": "/v1/headlines/stream",
                "method": "GET",
                "intent": "session",
                "price_per_unit": state.pricing.headline_tick_cost_str,
                "unit": "headline",
                "description": "Real-time SSE headline stream, metered per headline",
                "parameters": [
                    {"name": "topics", "required": false, "description": "Comma-separated topic filter"},
                    {"name": "region", "required": false, "description": "Region filter"},
                    {"name": "sources", "required": false, "description": "Comma-separated source ID filter"},
                ],
            },
            {
                "path": "/v1/headlines/search",
                "method": "GET",
                "intent": "charge",
                "price": state.pricing.search_charge,
                "description": "Full-text search across ingested headlines",
                "parameters": [
                    {"name": "q", "required": true, "description": "Search query (max 500 characters)"},
                    {"name": "topics", "required": false, "description": "Comma-separated topic filter"},
                    {"name": "region", "required": false, "description": "Region filter"},
                    {"name": "sources", "required": false, "description": "Comma-separated source ID filter"},
                    {"name": "from", "required": false, "description": "Start date filter (ISO 8601)"},
                    {"name": "to", "required": false, "description": "End date filter (ISO 8601)"},
                    {"name": "limit", "required": false, "default": 20, "description": "Results per page (1-100)"},
                    {"name": "offset", "required": false, "default": 0, "description": "Pagination offset (0-10000)"},
                ],
            },
            {
                "path": "/v1/articles/{id}",
                "method": "GET",
                "intent": "charge",
                "price": state.pricing.article_charge,
                "description": "Retrieve full article content by ID",
                "parameters": [
                    {"name": "id", "in": "path", "required": true, "description": "Article ID"},
                ],
            },
        ],
        "meta_url": "/v1/meta",
    }))
}
