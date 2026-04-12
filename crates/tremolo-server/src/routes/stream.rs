use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use mpp::protocol::core::headers::{
    extract_payment_scheme, format_www_authenticate, parse_authorization,
};
use mpp::protocol::methods::tempo::SessionReceipt;
use mpp::server::SessionChallengeOptions;
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgListener;
use tokio_stream::StreamExt;

use std::time::Duration;

use crate::AppState;
use crate::error::ProblemDetails;
use crate::payments::{self, PATHUSD};
use crate::query_helpers;

/// SSE comment sent periodically to keep the connection alive.
/// SSE comments (lines starting with `:`) are ignored by conforming parsers
/// and are not charged by the MPP metering layer.
const SSE_KEEPALIVE: &str = ": keepalive\n\n";

/// Interval between keep-alive comments.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);

/// OpenAI-compatible SSE envelope — avoids double serialization via `serde_json::json!`.
#[derive(Serialize)]
struct SseChunk<'a> {
    choices: [SseChoice<'a>; 1],
}

#[derive(Serialize)]
struct SseChoice<'a> {
    delta: SseDelta<'a>,
    index: u8,
}

#[derive(Serialize)]
struct SseDelta<'a> {
    content: &'a str,
}

impl<'a> SseChunk<'a> {
    fn new(content: &'a str) -> Self {
        Self { choices: [SseChoice { delta: SseDelta { content }, index: 0 }] }
    }
}

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    pub topics: Option<String>,
    pub region: Option<String>,
    pub sources: Option<String>,
}

/// Extract channelId from credential payload, falling back to receipt reference.
fn resolve_channel_id<'a>(
    credential: &'a mpp::protocol::core::PaymentCredential,
    receipt: &'a mpp::protocol::core::Receipt,
) -> &'a str {
    credential.payload.get("channelId").and_then(|v| v.as_str()).unwrap_or(&receipt.reference)
}

/// Build a base64url-encoded SessionReceipt header value.
///
/// Returns `Err` if the receipt cannot be serialized (structurally unlikely
/// but avoids silently producing an empty receipt header).
fn build_receipt_header(
    timestamp: &str,
    challenge_id: &str,
    channel_id: &str,
) -> Result<String, ProblemDetails> {
    let session_receipt = SessionReceipt::new(timestamp, challenge_id, channel_id, "0", "0");
    let receipt_json = serde_json::to_string(&session_receipt).map_err(|e| {
        tracing::error!(error = %e, "failed to serialize session receipt");
        ProblemDetails::internal("payment receipt serialization failed")
    })?;
    Ok(mpp::protocol::core::types::base64url_encode(receipt_json.as_bytes()))
}

pub async fn stream_headlines(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<StreamQuery>,
) -> Result<Response, ProblemDetails> {
    if let Some(ref pay) = state.payments {
        return handle_paid_stream(&state, &headers, &query, pay).await;
    }
    free_stream(&state, &query).await
}

/// Handle the paid session flow: 402 → open → voucher → metered SSE.
async fn handle_paid_stream(
    state: &AppState,
    headers: &HeaderMap,
    query: &StreamQuery,
    pay: &crate::PaymentState,
) -> Result<Response, ProblemDetails> {
    let credential_str = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(extract_payment_scheme);

    // No credential → 402 with session challenge
    let cred_str = match credential_str {
        Some(c) => c.to_string(),
        None => {
            let recipient = pay.handler.recipient().unwrap_or("unknown");
            let challenge = pay
                .handler
                .session_challenge_with_details(
                    &state.pricing.headline_tick_cost_str,
                    PATHUSD,
                    recipient,
                    SessionChallengeOptions {
                        unit_type: Some("headline"),
                        description: Some("Real-time headline stream"),
                        ..Default::default()
                    },
                )
                .map_err(|e| {
                    tracing::error!(error = %e, "failed to create session challenge");
                    ProblemDetails::internal("payment setup failed")
                })?;

            let www_auth = format_www_authenticate(&challenge).map_err(|e| {
                tracing::error!(error = %e, "failed to format session challenge");
                ProblemDetails::internal("payment setup failed")
            })?;

            return Ok(payments::build_402(&www_auth));
        }
    };

    let credential = parse_authorization(&cred_str).map_err(|e| {
        tracing::debug!(error = %e, "invalid payment credential");
        ProblemDetails::bad_request("invalid payment credential")
    })?;

    let result = pay.handler.verify_session(&credential).await.map_err(|e| {
        tracing::debug!(error = %e, "session verification failed");
        ProblemDetails::bad_request("session verification failed")
    })?;

    // Management response (open/close/topUp).
    // The credential payload's `action` field indicates the operation type.
    // For channel-open: skip returning the management JSON — the channel is now
    // registered in the store, so we fall through to start the SSE stream
    // immediately. This lets clients stream from the very first request without
    // needing a separate follow-up voucher request.
    // For close/topUp: return the management response as JSON (no stream to start).
    if let Some(ref mgmt) = result.management_response {
        let action = credential.payload.get("action").and_then(|a| a.as_str());
        let is_close_or_topup = matches!(action, Some("close") | Some("topUp"));

        if is_close_or_topup {
            let channel_id = resolve_channel_id(&credential, &result.receipt);
            let receipt_header = build_receipt_header(
                &result.receipt.timestamp,
                &credential.challenge.id,
                channel_id,
            )?;
            let body = serde_json::to_string(&mgmt).map_err(|e| {
                tracing::error!(error = %e, "failed to serialize management response");
                ProblemDetails::internal("payment response serialization failed")
            })?;
            let mut response = (StatusCode::OK, body).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/json"),
            );
            if let Ok(val) = axum::http::HeaderValue::from_str(&receipt_header) {
                response
                    .headers_mut()
                    .insert(mpp::protocol::core::headers::PAYMENT_RECEIPT_HEADER, val);
            }
            return Ok(response);
        }
    }

    // Channel is open (or voucher) — start metered SSE stream.
    let channel_id = resolve_channel_id(&credential, &result.receipt).to_string();
    let challenge_id = credential.challenge.id.clone();

    tracing::info!(channel_id = %channel_id, "starting paid SSE stream");

    let receipt_header =
        build_receipt_header(&result.receipt.timestamp, &challenge_id, &channel_id)?;

    let headline_stream = build_headline_generator(state, query).await?;

    let event_stream = mpp::server::sse::serve(mpp::server::sse::ServeOptions {
        store: pay.store.clone(),
        channel_id,
        challenge_id,
        tick_cost: state.pricing.headline_tick_cost,
        generate: headline_stream,
        poll_interval_ms: 100,
    });

    let mut response = body_with_keepalive(Box::pin(event_stream)).into_response();
    for (k, v) in mpp::server::sse::sse_headers() {
        if let Ok(name) = axum::http::HeaderName::from_bytes(k.as_bytes())
            && let Ok(value) = axum::http::HeaderValue::from_str(v)
        {
            response.headers_mut().insert(name, value);
        }
    }
    if let Ok(val) = axum::http::HeaderValue::from_str(&receipt_header) {
        response.headers_mut().insert(mpp::protocol::core::headers::PAYMENT_RECEIPT_HEADER, val);
    }
    Ok(response)
}

/// Build a stream of JSON headline strings from PgListener notifications.
async fn build_headline_generator(
    state: &AppState,
    query: &StreamQuery,
) -> Result<std::pin::Pin<Box<dyn futures::Stream<Item = String> + Send>>, ProblemDetails> {
    let mut listener = PgListener::connect_with(&state.pool).await.map_err(|e| {
        tracing::error!(error = %e, "failed to create pg listener");
        ProblemDetails::internal("stream unavailable")
    })?;

    listener.listen("new_article").await.map_err(|e| {
        tracing::error!(error = %e, "failed to listen on new_article channel");
        ProblemDetails::internal("stream unavailable")
    })?;

    let pool = state.pool.clone();
    let metrics = state.metrics.clone();
    let topics = query_helpers::parse_csv(query.topics.as_deref());
    let sources = query_helpers::parse_csv(query.sources.as_deref());
    let region = query.region.clone();

    let stream = async_stream::stream! {
        loop {
            match listener.recv().await {
                Ok(notification) => {
                    let article_id = notification.payload();
                    let headline = tremolo_core::queries::get_headline_by_id(&pool, article_id).await;
                    if let Ok(Some(h)) = headline {
                        if let Some(ref filter_topics) = topics
                            && !h.topics.iter().any(|t| filter_topics.contains(t))
                        {
                            continue;
                        }
                        if let Some(ref filter_region) = region {
                            match &h.region {
                                Some(r) if r == filter_region => {}
                                _ => continue,
                            }
                        }
                        if let Some(ref filter_sources) = sources
                            && !filter_sources.contains(&h.source_id)
                        {
                            continue;
                        }

                        if let Ok(json) = serde_json::to_string(&h) {
                            metrics.headlines_streamed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            // Wrap in OpenAI-compatible streaming format so
                            // tempo-request's SSE parser can extract the content.
                            let wrapped = SseChunk::new(&json);
                            if let Ok(out) = serde_json::to_string(&wrapped) {
                                yield out;
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::error!(error = %e, "pg listener error, closing stream");
                    break;
                }
            }
        }
    };

    Ok(Box::pin(stream))
}

/// Wrap a stream of SSE event strings into an HTTP body with periodic keep-alive comments.
///
/// The input stream should yield fully-formed SSE events (including `event:`, `data:`, and
/// trailing `\n\n`). Keep-alive comments (`: keepalive\n\n`) are interleaved every
/// [`KEEPALIVE_INTERVAL`] to prevent idle timeouts without charging the client.
fn body_with_keepalive(
    event_stream: std::pin::Pin<Box<dyn futures::Stream<Item = String> + Send>>,
) -> Body {
    let body_stream = async_stream::stream! {
        let mut event_stream = std::pin::pin!(event_stream);
        let mut keepalive = tokio::time::interval(KEEPALIVE_INTERVAL);
        keepalive.tick().await; // consume the immediate first tick
        loop {
            tokio::select! {
                maybe_event = StreamExt::next(&mut event_stream) => {
                    match maybe_event {
                        Some(event) => yield Ok::<_, std::convert::Infallible>(event),
                        None => break,
                    }
                }
                _ = keepalive.tick() => {
                    yield Ok(SSE_KEEPALIVE.to_string());
                }
            }
        }
    };
    Body::from_stream(body_stream)
}

/// Free (unpaid) SSE stream.
async fn free_stream(state: &AppState, query: &StreamQuery) -> Result<Response, ProblemDetails> {
    let headline_stream = build_headline_generator(state, query).await?;

    // Wrap raw JSON strings into SSE event frames.
    let sse_stream = async_stream::stream! {
        let mut stream = std::pin::pin!(headline_stream);
        while let Some(json) = StreamExt::next(&mut stream).await {
            yield format!("event: message\ndata: {json}\n\n");
        }
    };

    let mut response = body_with_keepalive(Box::pin(sse_stream)).into_response();
    for (k, v) in mpp::server::sse::sse_headers() {
        if let Ok(name) = axum::http::HeaderName::from_bytes(k.as_bytes())
            && let Ok(value) = axum::http::HeaderValue::from_str(v)
        {
            response.headers_mut().insert(name, value);
        }
    }
    Ok(response)
}
