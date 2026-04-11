use std::sync::Arc;

use alloy::primitives::Address;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use mpp::protocol::core::Receipt;
use mpp::protocol::core::headers::{
    PAYMENT_RECEIPT_HEADER, extract_payment_scheme, format_receipt, format_www_authenticate,
    parse_authorization,
};
use mpp::server::{
    ChargeOptions, Mpp, SessionChannelStore, SessionMethodConfig, TempoChargeMethod, TempoConfig,
    TempoSessionMethod, tempo,
};

use crate::PaymentState;
use crate::error::ProblemDetails;
use tremolo_core::config::TremoloConfig;

/// Tempo Moderato testnet escrow contract address.
const MODERATO_ESCROW: &str = "0xe1c4d3dce17bc111181ddf716f75bae49e61a336";

/// Type alias for the fully configured payment handler.
pub type PaymentHandler = Mpp<
    TempoChargeMethod<mpp::server::TempoProvider>,
    TempoSessionMethod<mpp::server::TempoProvider>,
>;

// ---------------------------------------------------------------------------
// Pricing constants (all in one place)
// ---------------------------------------------------------------------------

/// Search query charge: $0.001.
pub const SEARCH_CHARGE: &str = "0.001";
/// Article detail charge: $0.005.
pub const ARTICLE_CHARGE: &str = "0.005";
/// Cost per headline in the SSE stream: $0.0001 = 100 base units (6 decimals).
pub const HEADLINE_TICK_COST: u128 = 100;
/// Pre-formatted string version (avoids per-request `.to_string()` allocation).
pub const HEADLINE_TICK_COST_STR: &str = "100";
/// pathUSD token address on Tempo.
pub const PATHUSD: &str = "0x20c0000000000000000000000000000000000000";

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Parse a comma-separated query parameter into a `Vec<String>`.
pub fn parse_csv(value: Option<&str>) -> Option<Vec<String>> {
    value.map(|s| s.split(',').map(|v| v.trim().to_string()).collect())
}

/// Run a handler behind an optional charge gate.
///
/// If MPP payments are configured, verifies payment before calling `handler_fn`.
/// If not configured, calls `handler_fn` directly (free mode).
pub async fn charge_or_free<F, Fut>(
    payments: &Option<Arc<PaymentState>>,
    headers: &HeaderMap,
    amount: &str,
    description: &str,
    handler_fn: F,
) -> Result<Response, ProblemDetails>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Response, ProblemDetails>>,
{
    if let Some(pay) = payments {
        match verify_charge_async(&pay.handler, headers, amount, description).await {
            Ok(receipt) => {
                let result = handler_fn().await?;
                return Ok(with_receipt_header(result, &receipt));
            }
            Err(challenge_resp) => return Ok(challenge_resp),
        }
    }
    handler_fn().await
}

// ---------------------------------------------------------------------------
// Initialization
// ---------------------------------------------------------------------------

/// Initialize the MPP payment handler from config.
///
/// Returns `None` if the required config (`recipient`) is not set,
/// allowing the server to run in free mode for development.
pub fn init_payments(config: &TremoloConfig) -> Option<(PaymentHandler, Arc<SessionChannelStore>)> {
    let recipient = match config.recipient.as_deref() {
        Some(r) => r,
        None => {
            tracing::warn!(
                "TREMOLO_RECIPIENT not set — running in FREE mode, all endpoints are unpaid"
            );
            return None;
        }
    };

    let base = Mpp::create(
        tempo(TempoConfig { recipient }).rpc_url("https://rpc.moderato.tempo.xyz").fee_payer(true),
    )
    .inspect_err(|e| tracing::error!(error = %e, "failed to create MPP handler"))
    .ok()?;

    let store = Arc::new(SessionChannelStore::new());

    let provider = mpp::server::tempo_provider("https://rpc.moderato.tempo.xyz")
        .inspect_err(|e| tracing::error!(error = %e, "failed to create Tempo provider"))
        .ok()?;

    let chain_id = mpp::tempo::MODERATO_CHAIN_ID;
    let escrow: Address = MODERATO_ESCROW.parse().ok()?;

    let session_method = TempoSessionMethod::new(
        provider,
        store.clone(),
        SessionMethodConfig { escrow_contract: escrow, chain_id, min_voucher_delta: 0 },
    );

    let handler = base.with_session_method(session_method);

    tracing::info!(recipient, "MPP payments initialized");
    Some((handler, store))
}

// ---------------------------------------------------------------------------
// Charge verification
// ---------------------------------------------------------------------------

/// Verify a charge credential from request headers.
///
/// Returns `Ok(receipt)` if payment is valid, or `Err(Response)` with a 402 challenge.
async fn verify_charge_async(
    handler: &PaymentHandler,
    headers: &HeaderMap,
    amount: &str,
    description: &str,
) -> Result<Receipt, Response> {
    let credential_str = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(extract_payment_scheme);

    let cred_str = match credential_str {
        Some(c) => c.to_string(),
        None => return Err(payment_required_response(handler, amount, description)),
    };

    let credential = parse_authorization(&cred_str)
        .map_err(|_| payment_required_response(handler, amount, description))?;

    handler.verify_credential(&credential).await.map_err(|e| {
        tracing::debug!(error = %e, "charge verification failed");
        payment_required_response(handler, amount, description)
    })
}

/// Build a 402 Payment Required response with a charge challenge.
fn payment_required_response(
    handler: &PaymentHandler,
    amount: &str,
    description: &str,
) -> Response {
    match handler.charge_with_options(
        amount,
        ChargeOptions { description: Some(description), ..Default::default() },
    ) {
        Ok(challenge) => match format_www_authenticate(&challenge) {
            Ok(www_auth) => build_402(&www_auth),
            Err(e) => {
                tracing::error!(error = %e, "failed to format charge challenge");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        },
        Err(e) => {
            tracing::error!(error = %e, "failed to create charge challenge");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Construct the 402 response with the given `WWW-Authenticate` header value.
pub fn build_402(www_auth: &str) -> Response {
    (
        StatusCode::PAYMENT_REQUIRED,
        [("WWW-Authenticate", www_auth), ("Content-Type", "application/json")],
        r#"{"error":"Payment Required"}"#,
    )
        .into_response()
}

/// Attach a Payment-Receipt header to an existing response.
pub fn with_receipt_header(mut response: Response, receipt: &Receipt) -> Response {
    if let Ok(header_val) = format_receipt(receipt)
        && let Ok(val) = axum::http::HeaderValue::from_str(&header_val)
    {
        response.headers_mut().insert(PAYMENT_RECEIPT_HEADER, val);
    }
    response
}
