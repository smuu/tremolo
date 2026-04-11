use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub feed_url: String,
    pub region: Option<String>,
    pub default_topics: Vec<String>,
    pub poll_interval_s: i32,
    pub enabled: bool,
    pub last_polled_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Article {
    pub id: String,
    pub source_id: String,
    pub title: String,
    pub body: Option<String>,
    pub body_type: String,
    pub url: String,
    pub url_hash: String,
    pub topics: Vec<String>,
    pub region: Option<String>,
    pub published_at: DateTime<Utc>,
    pub ingested_at: DateTime<Utc>,
}

/// Lightweight projection for list/stream responses (no body).
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ArticleHeadline {
    pub id: String,
    pub title: String,
    pub source_id: String,
    pub topics: Vec<String>,
    pub region: Option<String>,
    pub published_at: DateTime<Utc>,
}
