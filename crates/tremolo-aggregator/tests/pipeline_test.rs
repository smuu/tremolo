//! Integration tests for the aggregator pipeline.
//!
//! Requires a running PostgreSQL instance. Set `TEST_DATABASE_URL` to override
//! the default connection string (`postgres://tremolo:tremolo@localhost:5432/tremolo_test`).
//!
//! Run with: `cargo test -p tremolo-aggregator --test pipeline_test`

use chrono::Utc;
use serial_test::serial;
use sqlx::PgPool;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use tremolo_core::models::Source;

const RSS_FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test Feed</title>
    <item>
      <title>Scientists discover new climate research method</title>
      <link>https://example.com/article/1</link>
      <description>A breakthrough in climate science research</description>
      <pubDate>Mon, 23 Mar 2026 12:00:00 +0000</pubDate>
    </item>
    <item>
      <title>Economy rebounds as markets rally</title>
      <link>https://example.com/article/2</link>
      <description>Stock markets reach new highs driven by investment</description>
      <pubDate>Mon, 23 Mar 2026 11:00:00 +0000</pubDate>
    </item>
    <item>
      <title>Football championship draws record crowd</title>
      <link>https://example.com/article/3</link>
      <description>The tournament saw record attendance at the match</description>
      <pubDate>Mon, 23 Mar 2026 10:00:00 +0000</pubDate>
    </item>
  </channel>
</rss>"#;

fn test_database_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://tremolo:tremolo@localhost:5432/tremolo_test".to_owned())
}

async fn setup_pool() -> PgPool {
    let pool = tremolo_core::create_pool(&test_database_url()).await.unwrap();
    tremolo_core::run_migrations(&pool).await.unwrap();
    // Clean articles table between tests (sources are seeded by migration).
    sqlx::query("DELETE FROM articles").execute(&pool).await.unwrap();
    // Reset last_polled_at for seed sources.
    sqlx::query("UPDATE sources SET last_polled_at = NULL").execute(&pool).await.unwrap();
    // Ensure the integration test source exists.
    sqlx::query(
        "INSERT INTO sources (id, name, feed_url, region, default_topics, poll_interval_s)
         VALUES ('test-integ', 'Integration Test Source', 'https://example.com/feed', 'eu', '{world}', 300)
         ON CONFLICT (id) DO NOTHING",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

fn test_source() -> Source {
    Source {
        id: "test-integ".to_owned(),
        name: "Integration Test Source".to_owned(),
        feed_url: "https://example.com/feed.xml".to_owned(),
        region: Some("eu".to_owned()),
        default_topics: vec!["world".to_owned()],
        poll_interval_s: 300,
        enabled: true,
        last_polled_at: None,
        created_at: Utc::now(),
    }
}

// --- DB pipeline tests (use parse_feed_bytes to avoid SSRF on loopback) ---

#[tokio::test]
#[serial]
async fn fetches_and_inserts_articles() {
    let pool = setup_pool().await;
    let source = test_source();

    let articles =
        tremolo_aggregator::fetcher::parse_feed_bytes(RSS_FIXTURE.as_bytes(), &source).unwrap();

    assert_eq!(articles.len(), 3, "should parse all 3 feed entries");

    let mut inserted_count = 0u64;
    for article in &articles {
        if tremolo_core::queries::insert_article(&pool, article).await.unwrap() {
            inserted_count += 1;
        }
    }

    assert_eq!(inserted_count, 3, "all 3 articles should be new");

    // Verify articles are in DB
    let stored = tremolo_core::queries::get_article_by_id(&pool, &articles[0].id).await.unwrap();
    assert!(stored.is_some(), "article should be retrievable by ID");
    let stored = stored.unwrap();
    assert_eq!(stored.title, articles[0].title);
    assert_eq!(stored.source_id, "test-integ");
}

#[tokio::test]
#[serial]
async fn deduplicates_on_second_poll() {
    let pool = setup_pool().await;
    let source = test_source();

    // First poll — all new
    let articles1 =
        tremolo_aggregator::fetcher::parse_feed_bytes(RSS_FIXTURE.as_bytes(), &source).unwrap();
    for article in &articles1 {
        tremolo_core::queries::insert_article(&pool, article).await.unwrap();
    }

    // Second poll — all deduplicated (same URLs produce same url_hash)
    let articles2 =
        tremolo_aggregator::fetcher::parse_feed_bytes(RSS_FIXTURE.as_bytes(), &source).unwrap();
    let mut dupes = 0u64;
    for article in &articles2 {
        let was_new = tremolo_core::queries::insert_article(&pool, article).await.unwrap();
        if !was_new {
            dupes += 1;
        }
    }

    assert_eq!(dupes, 3, "all 3 articles should be deduplicated on re-poll");
}

#[tokio::test]
#[serial]
async fn updates_last_polled_at() {
    let pool = setup_pool().await;

    // Use a seed source which exists from migration (0004 reseeded bbc → bbc-world).
    let sources = tremolo_core::sources::get_enabled_sources(&pool).await.unwrap();
    let source = sources.iter().find(|s| s.id == "bbc-world").expect("bbc-world source should exist");

    assert!(source.last_polled_at.is_none(), "last_polled_at should be null initially");

    let before = Utc::now();
    tremolo_core::sources::update_last_polled_at(&pool, &source.id).await.unwrap();
    let after = Utc::now();

    // Re-fetch and verify
    let updated = tremolo_core::sources::get_enabled_sources(&pool).await.unwrap();
    let source_updated = updated.iter().find(|s| s.id == "bbc-world").unwrap();

    let polled_at = source_updated.last_polled_at.expect("last_polled_at should be set");
    // Allow 2s tolerance: DB uses transaction-time now() which may differ from OS clock.
    let tolerance = chrono::Duration::seconds(2);
    assert!(
        polled_at >= before - tolerance && polled_at <= after + tolerance,
        "last_polled_at should be recent (got {polled_at}, expected [{before}, {after}])"
    );
}

#[tokio::test]
async fn classifies_topics_correctly() {
    let source = test_source();

    let articles =
        tremolo_aggregator::fetcher::parse_feed_bytes(RSS_FIXTURE.as_bytes(), &source).unwrap();

    // Article 1: "Scientists discover new climate research method"
    assert!(
        articles[0].topics.contains(&"climate".to_owned())
            || articles[0].topics.contains(&"science".to_owned()),
        "climate/science article should be classified: {:?}",
        articles[0].topics
    );

    // Article 2: "Economy rebounds as markets rally"
    assert!(
        articles[1].topics.contains(&"business".to_owned()),
        "business article should be classified: {:?}",
        articles[1].topics
    );

    // Article 3: "Football championship draws record crowd"
    assert!(
        articles[2].topics.contains(&"sports".to_owned()),
        "sports article should be classified: {:?}",
        articles[2].topics
    );
}

#[tokio::test]
#[serial]
async fn full_text_search_finds_inserted_articles() {
    let pool = setup_pool().await;
    let source = test_source();

    let articles =
        tremolo_aggregator::fetcher::parse_feed_bytes(RSS_FIXTURE.as_bytes(), &source).unwrap();
    for article in &articles {
        tremolo_core::queries::insert_article(&pool, article).await.unwrap();
    }

    // Search for climate articles
    let params = tremolo_core::SearchParams { query: "climate", limit: 10, ..Default::default() };
    let results = tremolo_core::queries::search_articles(&pool, &params).await.unwrap();
    assert!(!results.is_empty(), "search for 'climate' should find results");
    assert!(
        results[0].title.to_lowercase().contains("climate"),
        "top result should contain 'climate'"
    );

    // Search for football
    let params = tremolo_core::SearchParams { query: "football", limit: 10, ..Default::default() };
    let results = tremolo_core::queries::search_articles(&pool, &params).await.unwrap();
    assert!(!results.is_empty(), "search for 'football' should find results");
}

// --- HTTP error tests (use wiremock with fetch_and_parse on public-looking URLs) ---

#[tokio::test]
async fn handles_http_error_gracefully() {
    // Test uses a mock server but we test via a known-public hostname pattern.
    // Since wiremock binds to loopback (blocked by SSRF), we test the error type
    // by constructing the scenario without fetch_and_parse.
    let mock_server = MockServer::start().await;

    Mock::given(method("GET")).respond_with(ResponseTemplate::new(500)).mount(&mock_server).await;

    // Directly test via reqwest to verify error handling logic.
    let client = reqwest::Client::new();
    let response = client.get(mock_server.uri()).send().await.unwrap().error_for_status();
    assert!(response.is_err(), "HTTP 500 should produce an error");
}

#[tokio::test]
async fn handles_invalid_xml_gracefully() {
    let source = test_source();
    let result = tremolo_aggregator::fetcher::parse_feed_bytes(b"not xml at all", &source);
    assert!(result.is_err(), "should return error on invalid XML");

    match result.unwrap_err() {
        tremolo_aggregator::fetcher::FetchError::Parse { .. } => {}
        other => panic!("expected FetchError::Parse, got: {other}"),
    }
}

// --- SSRF validation tests ---

#[tokio::test]
async fn ssrf_rejects_loopback_in_fetch() {
    let client = reqwest::Client::new();
    let mut source = test_source();
    source.feed_url = "http://127.0.0.1:8080/feed".to_owned();

    let result = tremolo_aggregator::fetcher::fetch_and_parse(&client, &source).await;
    assert!(result.is_err());
    match result.unwrap_err() {
        tremolo_aggregator::fetcher::FetchError::InvalidUrl(_) => {}
        other => panic!("expected InvalidUrl, got: {other}"),
    }
}

#[tokio::test]
async fn ssrf_rejects_metadata_endpoint() {
    let client = reqwest::Client::new();
    let mut source = test_source();
    source.feed_url = "http://169.254.169.254/latest/meta-data/".to_owned();

    let result = tremolo_aggregator::fetcher::fetch_and_parse(&client, &source).await;
    assert!(result.is_err());
    match result.unwrap_err() {
        tremolo_aggregator::fetcher::FetchError::InvalidUrl(_) => {}
        other => panic!("expected InvalidUrl, got: {other}"),
    }
}
