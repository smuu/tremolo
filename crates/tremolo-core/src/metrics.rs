use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

/// Application-wide counters shared across aggregator and server.
///
/// Uses relaxed ordering — counters are advisory, not transactional.
#[derive(Debug, Default)]
pub struct Metrics {
    pub articles_ingested: AtomicU64,
    pub articles_served: AtomicU64,
    pub searches_served: AtomicU64,
    pub headlines_streamed: AtomicU64,
    pub payments_received: AtomicU64,
}

impl Metrics {
    pub fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            articles_ingested: self.articles_ingested.load(Ordering::Relaxed),
            articles_served: self.articles_served.load(Ordering::Relaxed),
            searches_served: self.searches_served.load(Ordering::Relaxed),
            headlines_streamed: self.headlines_streamed.load(Ordering::Relaxed),
            payments_received: self.payments_received.load(Ordering::Relaxed),
        }
    }

    /// Increment a content counter and, if paid, the payments counter.
    pub fn record_served(&self, counter: &AtomicU64, paid: bool) {
        counter.fetch_add(1, Ordering::Relaxed);
        if paid {
            self.payments_received.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct MetricsSnapshot {
    pub articles_ingested: u64,
    pub articles_served: u64,
    pub searches_served: u64,
    pub headlines_streamed: u64,
    pub payments_received: u64,
}
