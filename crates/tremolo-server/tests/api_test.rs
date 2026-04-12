//! Integration tests for the tremolo-server API endpoints.
//!
//! Requires a running PostgreSQL instance. Set `TEST_DATABASE_URL` to override
//! the default connection string (`postgres://tremolo:tremolo@localhost:5432/tremolo_test`).
//!
//! Run with: `cargo test -p tremolo-server --test api_test`

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::{TimeZone, Utc};
use http_body_util::BodyExt;
use serial_test::serial;
use sqlx::PgPool;
use tower::ServiceExt;

use tremolo_core::models::Article;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn test_database_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://tremolo:tremolo@localhost:5432/tremolo_test".to_owned())
}

async fn setup_pool() -> PgPool {
    let pool = tremolo_core::create_pool(&test_database_url()).await.unwrap();
    tremolo_core::run_migrations(&pool).await.unwrap();
    sqlx::query("DELETE FROM articles").execute(&pool).await.unwrap();
    pool
}

fn app(pool: PgPool) -> axum::Router {
    tremolo_server::router(tremolo_server::AppState {
        pool,
        payments: None,
        metrics: std::sync::Arc::new(tremolo_core::Metrics::default()),
        network: tremolo_server::NetworkConfig {
            rpc_url: "https://rpc.moderato.tempo.xyz".to_string(),
            chain_id: 42431,
        },
    })
}

fn make_article(
    id: &str,
    title: &str,
    body: &str,
    topics: Vec<String>,
    published_at: chrono::DateTime<Utc>,
) -> Article {
    Article {
        id: id.to_string(),
        source_id: "bbc".to_string(),
        title: title.to_string(),
        body: Some(body.to_string()),
        body_type: "summary".to_string(),
        url: format!("https://example.com/articles/{id}"),
        url_hash: format!("hash-{id}"),
        topics,
        region: Some("eu".to_string()),
        published_at,
        ingested_at: Utc::now(),
    }
}

async fn seed_articles(pool: &PgPool) -> Vec<Article> {
    let articles = vec![
        make_article(
            "test-1",
            "Scientists discover new climate research method",
            "A breakthrough in climate science research",
            vec!["science".to_string(), "climate".to_string()],
            Utc.with_ymd_and_hms(2026, 3, 23, 12, 0, 0).unwrap(),
        ),
        make_article(
            "test-2",
            "Economy rebounds as markets rally",
            "Stock markets reach new highs driven by investment",
            vec!["business".to_string()],
            Utc.with_ymd_and_hms(2026, 3, 23, 11, 0, 0).unwrap(),
        ),
        make_article(
            "test-3",
            "Football championship draws record crowd",
            "The tournament saw record attendance at the match",
            vec!["sports".to_string()],
            Utc.with_ymd_and_hms(2026, 3, 23, 10, 0, 0).unwrap(),
        ),
    ];

    for article in &articles {
        tremolo_core::queries::insert_article(pool, article).await.unwrap();
    }

    articles
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

// ---------------------------------------------------------------------------
// Health
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn healthz_returns_ok() {
    let pool = setup_pool().await;
    let resp = app(pool).oneshot(get("/healthz")).await.unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    let json = body_json(resp).await;
    assert_eq!(json["status"], "ok");
}

// ---------------------------------------------------------------------------
// Search — Happy Path
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn search_returns_matching_results() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool).oneshot(get("/v1/headlines/search?q=climate")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    let data = json["data"].as_array().unwrap();
    assert!(!data.is_empty(), "search for 'climate' should find results");
    assert!(data[0]["title"].as_str().unwrap().to_lowercase().contains("climate"));
    assert_eq!(json["meta"]["query"], "climate");
    assert!(json["meta"]["count"].as_u64().unwrap() > 0);
}

#[tokio::test]
#[serial]
async fn search_returns_empty_for_no_match() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool).oneshot(get("/v1/headlines/search?q=xyznonexistent")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    assert_eq!(json["data"].as_array().unwrap().len(), 0);
    assert_eq!(json["meta"]["count"], 0);
}

#[tokio::test]
#[serial]
async fn search_respects_limit() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool).oneshot(get("/v1/headlines/search?q=the&limit=1")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    assert!(json["data"].as_array().unwrap().len() <= 1);
}

#[tokio::test]
#[serial]
async fn search_clamps_limit_to_100() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool).oneshot(get("/v1/headlines/search?q=the&limit=999")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    assert_eq!(json["meta"]["limit"], 100);
}

#[tokio::test]
#[serial]
async fn search_default_limit_is_20() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool).oneshot(get("/v1/headlines/search?q=the")).await.unwrap();
    let json = body_json(resp).await;
    assert_eq!(json["meta"]["limit"], 20);
}

#[tokio::test]
#[serial]
async fn search_clamps_offset() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    // Negative offset clamped to 0
    let resp =
        app(pool.clone()).oneshot(get("/v1/headlines/search?q=the&offset=-5")).await.unwrap();
    let json = body_json(resp).await;
    assert_eq!(json["meta"]["offset"], 0);

    // Large offset clamped to 10000
    let resp = app(pool).oneshot(get("/v1/headlines/search?q=the&offset=99999")).await.unwrap();
    let json = body_json(resp).await;
    assert_eq!(json["meta"]["offset"], 10000);
}

#[tokio::test]
#[serial]
async fn search_filters_by_topic() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool)
        .oneshot(get("/v1/headlines/search?q=record+championship+climate+research&topics=sports"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    let data = json["data"].as_array().unwrap();
    for item in data {
        let topics: Vec<&str> =
            item["topics"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
        assert!(topics.contains(&"sports"), "result should have sports topic");
    }
}

// ---------------------------------------------------------------------------
// Search — Validation
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn search_missing_q_returns_400() {
    let pool = setup_pool().await;

    let resp = app(pool).oneshot(get("/v1/headlines/search")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    let json = body_json(resp).await;
    assert_eq!(json["status"], 400);
    assert_eq!(json["title"], "Bad Request");
    assert!(json["detail"].as_str().unwrap().contains("missing required parameter"));

    // Verify RFC 9457 content type
    // Note: actual content-type may be overridden by axum::Json
}

#[tokio::test]
#[serial]
async fn search_empty_q_returns_400() {
    let pool = setup_pool().await;

    let resp = app(pool).oneshot(get("/v1/headlines/search?q=")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    let json = body_json(resp).await;
    assert!(json["detail"].as_str().unwrap().contains("must not be empty"));
}

#[tokio::test]
#[serial]
async fn search_q_too_long_returns_400() {
    let pool = setup_pool().await;
    let long_q: String = "a".repeat(501);

    let resp = app(pool).oneshot(get(&format!("/v1/headlines/search?q={long_q}"))).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    let json = body_json(resp).await;
    assert!(json["detail"].as_str().unwrap().contains("500 characters"));
}

#[tokio::test]
#[serial]
async fn search_q_exactly_500_succeeds() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;
    let q_500: String = "a".repeat(500);

    let resp = app(pool).oneshot(get(&format!("/v1/headlines/search?q={q_500}"))).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

// ---------------------------------------------------------------------------
// Articles
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn get_article_returns_existing() {
    let pool = setup_pool().await;
    let articles = seed_articles(&pool).await;

    let resp = app(pool).oneshot(get(&format!("/v1/articles/{}", articles[0].id))).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    assert_eq!(json["data"]["id"], articles[0].id);
    assert_eq!(json["data"]["title"], articles[0].title);
    assert!(json["data"]["body"].is_string());
    assert!(json["data"]["url"].is_string());
}

#[tokio::test]
#[serial]
async fn get_article_not_found_returns_404() {
    let pool = setup_pool().await;

    let resp = app(pool).oneshot(get("/v1/articles/nonexistent-12345")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    let json = body_json(resp).await;
    assert_eq!(json["status"], 404);
    assert_eq!(json["title"], "Not Found");
    assert!(json["detail"].as_str().unwrap().contains("article not found"));
}

// ---------------------------------------------------------------------------
// SSE Stream
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn stream_returns_correct_headers() {
    let pool = setup_pool().await;

    let resp = app(pool).oneshot(get("/v1/headlines/stream")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let ct = resp.headers().get("content-type").unwrap().to_str().unwrap();
    assert!(
        ct.starts_with("text/event-stream"),
        "content-type should be text/event-stream, got {ct}"
    );

    let cc = resp.headers().get("cache-control").unwrap().to_str().unwrap();
    assert!(cc.contains("no-cache"), "cache-control should contain no-cache");
}

#[tokio::test]
#[serial]
async fn stream_emits_headline_on_notify() {
    let pool = setup_pool().await;
    let articles = seed_articles(&pool).await;
    let article_id = &articles[0].id;

    let resp = app(pool.clone()).oneshot(get("/v1/headlines/stream")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let mut body = resp.into_body();

    // Trigger a notification
    sqlx::query("SELECT pg_notify('new_article', $1)")
        .bind(article_id)
        .execute(&pool)
        .await
        .unwrap();

    // Collect first frame with timeout
    let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
        .await
        .expect("timed out waiting for SSE event")
        .expect("body stream ended")
        .expect("frame error");

    let event_text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(
        event_text.starts_with("event: headline\ndata: "),
        "SSE event should start with 'event: headline\\ndata: ', got: {event_text}"
    );

    // Parse the data payload as JSON
    let data_line = event_text.lines().find(|l| l.starts_with("data: ")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&data_line[6..]).unwrap();
    assert_eq!(json["id"], *article_id);
    assert!(json["title"].is_string());
    assert!(json["source_id"].is_string());
}

#[tokio::test]
#[serial]
async fn stream_filters_by_topic() {
    let pool = setup_pool().await;
    let articles = seed_articles(&pool).await;

    // Stream filtered to sports only
    let resp = app(pool.clone()).oneshot(get("/v1/headlines/stream?topics=sports")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut body = resp.into_body();

    // Notify for the climate article (test-1, topics: science,climate) — should be filtered out
    sqlx::query("SELECT pg_notify('new_article', $1)")
        .bind(&articles[0].id)
        .execute(&pool)
        .await
        .unwrap();

    // Notify for the sports article (test-3, topics: sports) — should pass filter
    sqlx::query("SELECT pg_notify('new_article', $1)")
        .bind(&articles[2].id)
        .execute(&pool)
        .await
        .unwrap();

    // The first event we receive should be the sports article
    let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
        .await
        .expect("timed out waiting for SSE event")
        .expect("body stream ended")
        .expect("frame error");

    let event_text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    let data_line = event_text.lines().find(|l| l.starts_with("data: ")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&data_line[6..]).unwrap();
    assert_eq!(
        json["id"], articles[2].id,
        "should receive the sports article, not the climate one"
    );
}

// ---------------------------------------------------------------------------
// Edge Cases
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn search_handles_special_characters() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    // Apostrophes, ampersands — should not cause SQL errors
    let resp = app(pool).oneshot(get("/v1/headlines/search?q=O'Brien%20%26%20Sons")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
#[serial]
async fn search_handles_sql_injection_attempt() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool.clone())
        .oneshot(get("/v1/headlines/search?q=';%20DROP%20TABLE%20articles;%20--"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Verify articles table still exists
    let count: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM articles").fetch_one(&pool).await.unwrap();
    assert!(count.0 > 0, "articles table should still have data after injection attempt");
}

#[tokio::test]
#[serial]
async fn no_payment_headers_in_free_mode() {
    let pool = setup_pool().await;
    seed_articles(&pool).await;

    let resp = app(pool).oneshot(get("/v1/headlines/search?q=climate")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers().get("www-authenticate").is_none(),
        "should not have WWW-Authenticate in free mode"
    );
    assert!(
        resp.headers().get("payment-receipt").is_none(),
        "should not have Payment-Receipt in free mode"
    );
}

#[tokio::test]
#[serial]
async fn unknown_route_returns_404() {
    let pool = setup_pool().await;

    let resp = app(pool).oneshot(get("/v1/nonexistent")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------------------
// RFC 9457 ProblemDetails format
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn problem_details_400_format() {
    let pool = setup_pool().await;

    let resp = app(pool).oneshot(get("/v1/headlines/search")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    let ct = resp.headers().get("content-type").unwrap().to_str().unwrap();
    assert!(
        ct.contains("application/problem+json"),
        "400 should have problem+json content type, got {ct}"
    );

    let json = body_json(resp).await;
    assert_eq!(json["type"], "about:blank");
    assert_eq!(json["title"], "Bad Request");
    assert_eq!(json["status"], 400);
    assert!(json["detail"].is_string());
}

#[tokio::test]
#[serial]
async fn problem_details_404_format() {
    let pool = setup_pool().await;

    let resp = app(pool).oneshot(get("/v1/articles/does-not-exist")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    let ct = resp.headers().get("content-type").unwrap().to_str().unwrap();
    assert!(
        ct.contains("application/problem+json"),
        "404 should have problem+json content type, got {ct}"
    );

    let json = body_json(resp).await;
    assert_eq!(json["type"], "about:blank");
    assert_eq!(json["title"], "Not Found");
    assert_eq!(json["status"], 404);
    assert!(json["detail"].as_str().unwrap().contains("article not found"));
}

// ---------------------------------------------------------------------------
// Livez / Readyz / Enhanced Health
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn livez_always_returns_200() {
    let pool = setup_pool().await;
    let resp = app(pool).oneshot(get("/livez")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let json = body_json(resp).await;
    assert_eq!(json["status"], "alive");
}

#[tokio::test]
#[serial]
async fn readyz_returns_ready_when_db_available() {
    let pool = setup_pool().await;
    let resp = app(pool).oneshot(get("/readyz")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let json = body_json(resp).await;
    assert_eq!(json["status"], "ready");
}

#[tokio::test]
#[serial]
async fn healthz_includes_sources_and_payments() {
    let pool = setup_pool().await;
    let resp = app(pool).oneshot(get("/healthz")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    assert_eq!(json["status"], "ok");
    assert_eq!(json["database"], "connected");
    assert_eq!(json["payments"], "free_mode");
    assert!(json["sources"].is_array());
}

// ---------------------------------------------------------------------------
// Well-Known Payment
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn well_known_payment_returns_service_info() {
    let pool = setup_pool().await;
    let resp = app(pool).oneshot(get("/.well-known/payment")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    assert_eq!(json["service"], "tremolo");
    assert_eq!(json["version"], "1.0");
    assert!(!json["payments_enabled"].as_bool().unwrap());
    assert!(json["endpoints"].is_array());
    assert_eq!(json["endpoints"].as_array().unwrap().len(), 3);
    assert_eq!(json["network"]["chain_id"], 42431);
}

// ---------------------------------------------------------------------------
// Metrics
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn metrics_returns_counters() {
    let pool = setup_pool().await;
    let resp = app(pool).oneshot(get("/metrics")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let json = body_json(resp).await;
    assert_eq!(json["articles_ingested"], 0);
    assert_eq!(json["searches_served"], 0);
    assert_eq!(json["headlines_streamed"], 0);
    assert_eq!(json["payments_received"], 0);
}

// ---------------------------------------------------------------------------
// Request ID Header
// ---------------------------------------------------------------------------

#[tokio::test]
#[serial]
async fn responses_include_request_id_header() {
    let pool = setup_pool().await;
    let resp = app(pool).oneshot(get("/livez")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let request_id = resp.headers().get("x-request-id");
    assert!(request_id.is_some(), "response should include x-request-id header");
    let id_str = request_id.unwrap().to_str().unwrap();
    assert!(!id_str.is_empty());
    // ULID is 26 characters
    assert_eq!(id_str.len(), 26, "x-request-id should be a 26-char ULID, got: {id_str}");
}
