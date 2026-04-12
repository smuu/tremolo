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

/// Type alias for the fully configured payment handler.
pub type PaymentHandler = Mpp<
    TempoChargeMethod<mpp::server::TempoProvider>,
    TempoSessionMethod<mpp::server::TempoProvider>,
>;

/// pathUSD token address on Tempo.
pub const PATHUSD: &str = "0x20c0000000000000000000000000000000000000";

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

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
/// Returns `None` when `config.paid` is false (free mode), or when a
/// required configuration value is missing/invalid (logged as an error).
pub fn init_payments(config: &TremoloConfig) -> Option<(PaymentHandler, Arc<SessionChannelStore>)> {
    if !config.paid {
        tracing::info!("running in FREE mode (TREMOLO_PAID not set)");
        return None;
    }

    let recipient = match config.recipient.as_deref() {
        Some(r) => r,
        None => {
            tracing::error!("TREMOLO_PAID=true but TREMOLO_RECIPIENT is not set");
            return None;
        }
    };

    let secret_key = match config.secret_key.as_deref() {
        Some(k) => k,
        None => {
            tracing::error!("TREMOLO_PAID=true but TREMOLO_SECRET_KEY is not set");
            return None;
        }
    };

    let mut builder = tempo(TempoConfig { recipient })
        .rpc_url(&config.rpc_url)
        .secret_key(secret_key)
        .chain_id(config.chain_id);

    // Enable fee sponsorship when explicitly opted in via TREMOLO_FEE_PAYER=true.
    // Requires TREMOLO_SECRET_KEY to be set — the signer's account must hold enough
    // pathUSD to cover gas fees on behalf of clients.
    if config.fee_payer {
        match config.secret_key.as_deref() {
            Some(key_hex) => match key_hex.parse::<alloy::signers::local::PrivateKeySigner>() {
                Ok(signer) => {
                    tracing::info!(
                        address = %signer.address(),
                        "fee sponsorship enabled"
                    );
                    builder = builder.fee_payer(true).fee_payer_signer(signer);
                }
                Err(e) => {
                    tracing::error!(error = %e, "TREMOLO_FEE_PAYER=true but TREMOLO_SECRET_KEY is invalid");
                    return None;
                }
            },
            None => {
                tracing::error!("TREMOLO_FEE_PAYER=true but TREMOLO_SECRET_KEY is not set");
                return None;
            }
        }
    }

    let base = Mpp::create(builder)
        .inspect_err(|e| tracing::error!(error = %e, "failed to create MPP handler"))
        .ok()?;

    // TODO: the mpp crate only provides an in-memory store (`InMemoryChannelStore`
    // aliased as `SessionChannelStore`). All channel state is lost on restart.
    // There is no `FileChannelStore`, `SqlChannelStore`, or similar persistent
    // implementation. Until the mpp crate exposes a persistent store, this is a
    // known limitation: clients must re-open their payment channels after a
    // server restart.
    tracing::warn!("payment channel state is in-memory only; all channels will be lost on restart");
    let store = Arc::new(SessionChannelStore::new());

    let provider = mpp::server::tempo_provider(&config.rpc_url)
        .inspect_err(|e| tracing::error!(error = %e, "failed to create Tempo provider"))
        .ok()?;

    let chain_id = config.chain_id;
    let escrow: Address = config
        .escrow_address
        .parse()
        .map_err(|e| {
            tracing::error!(
                address = %config.escrow_address,
                error = %e,
                "TREMOLO_ESCROW_ADDRESS is not a valid Ethereum address"
            );
        })
        .ok()?;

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
