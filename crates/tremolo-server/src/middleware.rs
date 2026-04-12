use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use tracing::Instrument;

/// Middleware that generates a request ID (ULID), adds it to the tracing span,
/// and returns it as an `X-Request-Id` response header.
pub async fn request_id(mut request: Request, next: Next) -> Response {
    let request_id = ulid::Ulid::new().to_string();

    // Store in request extensions for downstream handlers
    request.extensions_mut().insert(RequestId(request_id.clone()));

    let span = tracing::info_span!(
        "request",
        request_id = %request_id,
        method = %request.method(),
        path = %request.uri().path(),
    );

    let mut response = next.run(request).instrument(span).await;

    if let Ok(val) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", val);
    }

    response
}

/// Newtype for extracting the request ID from extensions.
#[derive(Clone, Debug)]
pub struct RequestId(pub String);
