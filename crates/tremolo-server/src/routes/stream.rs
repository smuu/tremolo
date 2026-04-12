use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use mpp::protocol::core::headers::{
    extract_payment_scheme, format_www_authenticate, parse_authorization,
};
use mpp::server::SessionChallengeOptions;
use serde::Deserialize;
use sqlx::postgres::PgListener;
use tokio_stream::StreamExt;

use crate::AppState;
use crate::error::ProblemDetails;
use crate::payments::{self, HEADLINE_TICK_COST, HEADLINE_TICK_COST_STR, PATHUSD};

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    pub topics: Option<String>,
    pub region: Option<String>,
    pub sources: Option<String>,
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
                    HEADLINE_TICK_COST_STR,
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

    // Management response (open/close/topUp) — return directly
    if let Some(mgmt) = result.management_response {
        let receipt_header =
            mpp::protocol::core::headers::format_receipt(&result.receipt).unwrap_or_default();
        let body = serde_json::to_string(&mgmt).map_err(|e| {
            tracing::error!(error = %e, "failed to serialize management response");
            ProblemDetails::internal("payment response serialization failed")
        })?;
        let mut response = (StatusCode::OK, body).into_response();
        response
            .headers_mut()
            .insert(header::CONTENT_TYPE, axum::http::HeaderValue::from_static("application/json"));
        if let Ok(val) = axum::http::HeaderValue::from_str(&receipt_header) {
            response
                .headers_mut()
                .insert(mpp::protocol::core::headers::PAYMENT_RECEIPT_HEADER, val);
        }
        return Ok(response);
    }

    // Content request (voucher) — start metered SSE stream
    let channel_id = result.receipt.reference.clone();
    let challenge_id = credential.challenge.id.clone();

    let headline_stream = build_headline_generator(state, query).await?;

    let event_stream = mpp::server::sse::serve(mpp::server::sse::ServeOptions {
        store: pay.store.clone(),
        channel_id,
        challenge_id,
        tick_cost: HEADLINE_TICK_COST,
        generate: headline_stream,
        poll_interval_ms: 100,
    });

    let body_stream = async_stream::stream! {
        let mut event_stream = std::pin::pin!(event_stream);
        while let Some(event) = StreamExt::next(&mut event_stream).await {
            yield Ok::<_, std::convert::Infallible>(event);
        }
    };

    let mut response = Body::from_stream(body_stream).into_response();
    for (k, v) in mpp::server::sse::sse_headers() {
        response.headers_mut().insert(
            axum::http::HeaderName::from_static(k),
            axum::http::HeaderValue::from_static(v),
        );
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
    let topics = payments::parse_csv(query.topics.as_deref());
    let sources = payments::parse_csv(query.sources.as_deref());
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
                            yield json;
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

/// Free (unpaid) SSE stream.
async fn free_stream(state: &AppState, query: &StreamQuery) -> Result<Response, ProblemDetails> {
    let headline_stream = build_headline_generator(state, query).await?;

    let body_stream = async_stream::stream! {
        let mut stream = std::pin::pin!(headline_stream);
        while let Some(json) = StreamExt::next(&mut stream).await {
            let event = format!("event: headline\ndata: {json}\n\n");
            yield Ok::<_, std::convert::Infallible>(event);
        }
    };

    let body = Body::from_stream(body_stream);
    Ok((
        [
            (header::CONTENT_TYPE, "text/event-stream; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache, no-transform"),
            (header::CONNECTION, "keep-alive"),
        ],
        body,
    )
        .into_response())
}
