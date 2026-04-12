use std::io::Cursor;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use chrono::Utc;
use sha2::{Digest, Sha256};
use tremolo_core::models::{Article, Source};
use url::Url;

use crate::classifier;

/// Maximum response body size (10 MiB). Feeds larger than this are rejected.
const MAX_FEED_BYTES: u64 = 10 * 1024 * 1024;

/// Maximum entries processed per feed per poll cycle.
const MAX_ENTRIES_PER_FEED: usize = 500;

/// Maximum length for article URLs stored in the database.
const MAX_URL_LENGTH: usize = 2048;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("HTTP request failed for {url}: {source}")]
    Http { url: String, source: reqwest::Error },
    #[error("feed parse failed for {url}: {msg}")]
    Parse { url: String, msg: String },
    #[error("invalid or disallowed feed URL: {0}")]
    InvalidUrl(String),
    #[error("response too large for {url}: {bytes} bytes")]
    TooLarge { url: String, bytes: u64 },
}

/// Validate that a feed URL uses http(s) and does not target private networks.
///
/// Checks literal IP addresses (v4 and v6) against loopback, private, and
/// link-local ranges. Also blocks IPv4-mapped and 6to4 IPv6 addresses that
/// embed private IPv4 addresses. Domain hostnames are checked against a
/// blocklist of known cloud metadata endpoints.
///
/// Note: this does not protect against DNS rebinding (hostname resolving to a
/// private IP after validation). Deploy behind an egress proxy or use a custom
/// `reqwest::dns::Resolve` for post-resolution IP validation.
pub(crate) fn validate_feed_url(raw: &str) -> Result<Url, FetchError> {
    let u = Url::parse(raw).map_err(|_| FetchError::InvalidUrl(raw.to_owned()))?;

    if !matches!(u.scheme(), "http" | "https") {
        return Err(FetchError::InvalidUrl(raw.to_owned()));
    }

    match u.host() {
        Some(url::Host::Ipv4(v4)) => {
            if is_blocked_ip(IpAddr::V4(v4)) {
                return Err(FetchError::InvalidUrl(raw.to_owned()));
            }
        }
        Some(url::Host::Ipv6(v6)) => {
            if is_blocked_ip(IpAddr::V6(v6)) {
                return Err(FetchError::InvalidUrl(raw.to_owned()));
            }
        }
        Some(url::Host::Domain(domain)) => {
            if domain.ends_with(".internal") {
                return Err(FetchError::InvalidUrl(raw.to_owned()));
            }
        }
        None => return Err(FetchError::InvalidUrl(raw.to_owned())),
    }

    Ok(u)
}

/// Check if an IP should be blocked (loopback, private, link-local).
fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            let octets = v6.octets();
            // ULA (fc00::/7)
            if octets[0] == 0xfc || octets[0] == 0xfd {
                return true;
            }
            // Link-local (fe80::/10)
            if octets[0] == 0xfe && (octets[1] & 0xc0) == 0x80 {
                return true;
            }
            // IPv4-mapped (::ffff:0:0/96) — check embedded v4
            if octets[..10] == [0; 10] && octets[10] == 0xff && octets[11] == 0xff {
                return is_blocked_v4(Ipv4Addr::new(
                    octets[12], octets[13], octets[14], octets[15],
                ));
            }
            // 6to4 (2002::/16) — check embedded v4
            if octets[0] == 0x20 && octets[1] == 0x02 {
                return is_blocked_v4(Ipv4Addr::new(octets[2], octets[3], octets[4], octets[5]));
            }
            false
        }
    }
}

/// Single-source IPv4 block check: loopback, private, link-local, CGNAT.
fn is_blocked_v4(v4: Ipv4Addr) -> bool {
    v4.is_loopback() || v4.is_private() || v4.is_link_local() || is_cgnat(v4) || v4.octets()[0] == 0 // 0.0.0.0/8 ("this" network)
}

/// RFC 6598 shared address space (100.64.0.0/10).
/// Covers CGNAT ranges and Alibaba Cloud metadata at 100.100.100.200.
fn is_cgnat(v4: Ipv4Addr) -> bool {
    let octets = v4.octets();
    octets[0] == 100 && (octets[1] & 0b1100_0000) == 0b0100_0000
}

/// Build a `reqwest::Client` with SSRF-safe redirect policy, timeouts, and
/// connection limits. Keeps the SSRF policy co-located with validation logic.
pub(crate) fn build_http_client() -> Result<reqwest::Client, reqwest::Error> {
    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 {
            return attempt.stop();
        }
        match validate_feed_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(_) => attempt.error("redirect target blocked by SSRF policy"),
        }
    });

    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .redirect(redirect_policy)
        .pool_max_idle_per_host(4)
        .build()
}

/// Fetch an RSS/Atom feed and normalize entries into `Article` structs.
///
/// Validates the feed URL against SSRF risks, caps response body size,
/// and limits entries per poll cycle. Skips entries that lack a valid URL.
/// Uses the source's `default_topics` as fallback when the classifier
/// finds no keyword matches.
pub async fn fetch_and_parse(
    client: &reqwest::Client,
    source: &Source,
) -> Result<Vec<Article>, FetchError> {
    let validated_url = validate_feed_url(&source.feed_url)?;

    let response = client
        .get(validated_url.as_str())
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| FetchError::Http { url: source.feed_url.clone(), source: e })?;

    if let Some(len) = response.content_length()
        && len > MAX_FEED_BYTES
    {
        return Err(FetchError::TooLarge { url: source.feed_url.clone(), bytes: len });
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|e| FetchError::Http { url: source.feed_url.clone(), source: e })?;

    if bytes.len() as u64 > MAX_FEED_BYTES {
        return Err(FetchError::TooLarge {
            url: source.feed_url.clone(),
            bytes: bytes.len() as u64,
        });
    }

    parse_feed_bytes(&bytes, source)
}

/// Parse raw feed bytes into normalized `Article` structs.
///
/// SSRF and size checks are not applied — callers must validate the source.
pub fn parse_feed_bytes(bytes: &[u8], source: &Source) -> Result<Vec<Article>, FetchError> {
    // feed-rs uses quick-xml which does not resolve external entities or DTDs.
    // Verify this remains true when upgrading feed-rs.
    let feed = feed_rs::parser::parse(Cursor::new(bytes))
        .map_err(|e| FetchError::Parse { url: source.feed_url.clone(), msg: e.to_string() })?;

    let articles: Vec<Article> = feed
        .entries
        .iter()
        .take(MAX_ENTRIES_PER_FEED)
        .filter_map(|entry| normalize_entry(entry, source))
        .collect();

    Ok(articles)
}

fn normalize_entry(entry: &feed_rs::model::Entry, source: &Source) -> Option<Article> {
    let now = Utc::now();
    let link = entry.links.first()?;
    let raw_url = &link.href;

    // Validate before cloning to avoid allocation on invalid entries.
    if raw_url.len() > MAX_URL_LENGTH {
        return None;
    }
    let parsed = Url::parse(raw_url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }

    let url = raw_url.clone();
    let title = entry.title.as_ref().map(|t| t.content.clone()).unwrap_or_default();

    let (body, body_type) = if let Some(s) = entry.summary.as_ref() {
        (Some(s.content.clone()), "summary")
    } else if let Some(b) = entry.content.as_ref().and_then(|c| c.body.as_ref()) {
        (Some(b.clone()), "full")
    } else {
        (None, "summary")
    };

    let topics = classifier::classify_topics(&title, body.as_deref());
    let topics = if topics.is_empty() { source.default_topics.clone() } else { topics };

    let published_at = entry.published.or(entry.updated).unwrap_or(now);

    let url_hash = url_hash_from_parsed(&parsed);

    Some(Article {
        id: ulid::Ulid::new().to_string(),
        source_id: source.id.clone(),
        title,
        body,
        body_type: body_type.to_owned(),
        url_hash,
        url,
        topics,
        region: source.region.clone(),
        published_at,
        ingested_at: now,
    })
}

/// SHA-256 hex digest of a canonicalized URL.
///
/// Canonicalization: lowercase scheme+host (done by `Url::parse`), strip
/// trailing slash from path. Paths are case-sensitive per RFC 3986.
fn url_hash_from_parsed(parsed: &Url) -> String {
    let s = parsed.as_str();
    // Strip trailing slash from path only (not after query/fragment).
    let canonical = if parsed.query().is_none() && parsed.fragment().is_none() {
        s.trim_end_matches('/')
    } else {
        s
    };
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_source() -> Source {
        Source {
            id: "test-source".to_owned(),
            name: "Test Source".to_owned(),
            feed_url: "https://example.com/feed.xml".to_owned(),
            region: Some("eu".to_owned()),
            default_topics: vec!["world".to_owned()],
            poll_interval_s: 300,
            enabled: true,
            last_polled_at: None,
            created_at: Utc::now(),
        }
    }

    fn parse_rss(xml: &str) -> Vec<feed_rs::model::Entry> {
        feed_rs::parser::parse(Cursor::new(xml.as_bytes()))
            .expect("test RSS fixture should parse")
            .entries
    }

    fn hash_url(raw: &str) -> String {
        let parsed = Url::parse(raw.trim()).unwrap();
        url_hash_from_parsed(&parsed)
    }

    const RSS_FULL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test Feed</title>
    <item>
      <title>New artificial intelligence model released</title>
      <link>https://example.com/article/1</link>
      <description>Researchers publish breakthrough in computing</description>
      <pubDate>Mon, 23 Mar 2026 12:00:00 +0000</pubDate>
    </item>
  </channel>
</rss>"#;

    const RSS_NO_LINK: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test Feed</title>
    <item>
      <title>Entry with no link</title>
      <description>This entry has no link element</description>
    </item>
  </channel>
</rss>"#;

    const RSS_NO_KEYWORDS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test Feed</title>
    <item>
      <title>Lorem ipsum dolor sit amet</title>
      <link>https://example.com/x</link>
    </item>
  </channel>
</rss>"#;

    const RSS_NO_DATE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test Feed</title>
    <item>
      <title>Dateless entry</title>
      <link>https://example.com/y</link>
    </item>
  </channel>
</rss>"#;

    #[test]
    fn normalizes_entry_with_all_fields() {
        let source = test_source();
        let entries = parse_rss(RSS_FULL);
        let article = normalize_entry(&entries[0], &source).unwrap();
        assert_eq!(article.source_id, "test-source");
        assert_eq!(article.title, "New artificial intelligence model released");
        assert!(article.body.as_deref().unwrap().contains("Researchers"));
        assert_eq!(article.body_type, "summary");
        assert_eq!(article.url, "https://example.com/article/1");
        assert_eq!(article.region, Some("eu".to_owned()));
        assert!(!article.id.is_empty());
        assert!(!article.url_hash.is_empty());
        assert!(article.topics.contains(&"technology".to_owned()));
    }

    #[test]
    fn skips_entry_without_link() {
        let source = test_source();
        let entries = parse_rss(RSS_NO_LINK);
        assert!(normalize_entry(&entries[0], &source).is_none());
    }

    #[test]
    fn uses_source_default_topics_when_classifier_returns_empty() {
        let source = test_source();
        let entries = parse_rss(RSS_NO_KEYWORDS);
        let article = normalize_entry(&entries[0], &source).unwrap();
        assert_eq!(article.topics, vec!["world".to_owned()]);
    }

    #[test]
    fn generates_consistent_url_hash() {
        let h1 = hash_url("https://example.com/article/1");
        let h2 = hash_url("https://example.com/article/1");
        assert_eq!(h1, h2);
    }

    #[test]
    fn canonicalizes_scheme_and_host_before_hashing() {
        let h1 = hash_url("https://Example.COM/article");
        let h2 = hash_url("https://example.com/article");
        assert_eq!(h1, h2);
    }

    #[test]
    fn preserves_path_case_in_hash() {
        let h1 = hash_url("https://example.com/Article");
        let h2 = hash_url("https://example.com/article");
        assert_ne!(h1, h2);
    }

    #[test]
    fn strips_trailing_slash_in_hash() {
        let h1 = hash_url("https://example.com/article/");
        let h2 = hash_url("https://example.com/article");
        assert_eq!(h1, h2);
    }

    #[test]
    fn uses_utc_now_when_no_published_date() {
        let source = test_source();
        let entries = parse_rss(RSS_NO_DATE);
        let before = Utc::now();
        let article = normalize_entry(&entries[0], &source).unwrap();
        let after = Utc::now();
        assert!(article.published_at >= before);
        assert!(article.published_at <= after);
    }

    // --- URL validation tests ---

    #[test]
    fn rejects_file_scheme_url() {
        assert!(validate_feed_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn rejects_loopback_url() {
        assert!(validate_feed_url("http://127.0.0.1/feed").is_err());
    }

    #[test]
    fn rejects_private_network_url() {
        assert!(validate_feed_url("http://10.0.0.1/feed").is_err());
        assert!(validate_feed_url("http://192.168.1.1/feed").is_err());
        assert!(validate_feed_url("http://172.16.0.1/feed").is_err());
    }

    #[test]
    fn rejects_link_local_url() {
        assert!(validate_feed_url("http://169.254.169.254/latest/meta-data/").is_err());
    }

    #[test]
    fn rejects_internal_hostname() {
        assert!(validate_feed_url("http://metadata.google.internal/computeMetadata").is_err());
    }

    #[test]
    fn rejects_ipv6_loopback_url() {
        assert!(validate_feed_url("http://[::1]/feed").is_err());
    }

    #[test]
    fn rejects_ipv6_link_local_url() {
        assert!(validate_feed_url("http://[fe80::1]/feed").is_err());
    }

    #[test]
    fn rejects_ipv6_ula_url() {
        assert!(validate_feed_url("http://[fd12:3456::1]/feed").is_err());
    }

    #[test]
    fn rejects_ipv4_mapped_private_ipv6() {
        assert!(validate_feed_url("http://[::ffff:192.168.1.1]/feed").is_err());
        assert!(validate_feed_url("http://[::ffff:127.0.0.1]/feed").is_err());
        assert!(validate_feed_url("http://[::ffff:169.254.169.254]/feed").is_err());
    }

    #[test]
    fn rejects_6to4_private_ipv6() {
        assert!(validate_feed_url("http://[2002:a00:1::]/feed").is_err());
        assert!(validate_feed_url("http://[2002:7f00:1::]/feed").is_err());
    }

    #[test]
    fn rejects_cgnat_range() {
        assert!(validate_feed_url("http://100.64.0.1/feed").is_err());
        assert!(validate_feed_url("http://100.127.255.254/feed").is_err());
    }

    #[test]
    fn rejects_alibaba_metadata_ip() {
        assert!(validate_feed_url("http://100.100.100.200/latest/meta-data").is_err());
    }

    #[test]
    fn rejects_this_network() {
        assert!(validate_feed_url("http://0.0.0.1/feed").is_err());
    }

    #[test]
    fn accepts_valid_https_url() {
        assert!(validate_feed_url("https://feeds.bbci.co.uk/news/rss.xml").is_ok());
    }

    #[test]
    fn rejects_javascript_article_url() {
        let source = test_source();
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Test Feed</title>
    <item>
      <title>Malicious entry</title>
      <link>javascript:alert(1)</link>
    </item>
  </channel>
</rss>"#;
        let entries = parse_rss(xml);
        assert!(normalize_entry(&entries[0], &source).is_none());
    }
}
