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
                "price_per_unit": payments::HEADLINE_TICK_COST_STR,
                "unit": "headline",
                "description": "Real-time SSE headline stream, metered per headline",
            },
            {
                "path": "/v1/headlines/search",
                "method": "GET",
                "intent": "charge",
                "price": payments::SEARCH_CHARGE,
                "description": "Full-text search across ingested headlines",
            },
            {
                "path": "/v1/articles/{id}",
                "method": "GET",
                "intent": "charge",
                "price": payments::ARTICLE_CHARGE,
                "description": "Retrieve full article content by ID",
            },
        ],
    }))
}
