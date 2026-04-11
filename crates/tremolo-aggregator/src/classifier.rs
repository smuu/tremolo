//! Keyword-based topic classification for news articles.
//!
//! Matches title and optional summary text against curated keyword lists
//! for each topic. Returns all matching topics sorted alphabetically.

const TOPIC_KEYWORDS: &[(&str, &[&str])] = &[
    (
        "business",
        &[
            "economy",
            "economic",
            "market",
            "stock",
            "trade",
            "inflation",
            "gdp",
            "bank",
            "finance",
            "investment",
            "recession",
            "fiscal",
            "monetary",
            "corporate",
            "revenue",
        ],
    ),
    (
        "climate",
        &[
            "climate",
            "carbon",
            "emissions",
            "warming",
            "renewable",
            "fossil fuel",
            "drought",
            "wildfire",
            "glacier",
            "deforestation",
            "sustainability",
            "net zero",
        ],
    ),
    (
        "conflict",
        &[
            "war",
            "military",
            "troops",
            "missile",
            "airstrike",
            "ceasefire",
            "invasion",
            "insurgent",
            "rebel",
            "siege",
            "casualt",
            "combat",
            "artillery",
            "drone strike",
        ],
    ),
    (
        "entertainment",
        &[
            "film",
            "movie",
            "album",
            "concert",
            "celebrity",
            "oscar",
            "grammy",
            "box office",
            "streaming",
            "tv show",
            "series premiere",
            "festival",
        ],
    ),
    (
        "health",
        &[
            "health",
            "vaccine",
            "pandemic",
            "hospital",
            "disease",
            "cancer",
            "mental health",
            " who ", // World Health Organization — space-bounded to avoid "whoever", "whole"
            "outbreak",
            "treatment",
            "diagnosis",
            "clinical trial",
            "pharmaceutical",
        ],
    ),
    (
        "politics",
        &[
            "election",
            "president",
            "parliament",
            "minister",
            "democrat",
            "republican",
            "legislation",
            "senate",
            "congress",
            "vote",
            "referendum",
            "coalition",
            "opposition",
            "diplomat",
            "sanction",
        ],
    ),
    (
        "science",
        &[
            "research",
            "scientist",
            "discovery",
            "nasa",
            "space",
            "physics",
            "biology",
            "chemistry",
            "genome",
            "experiment",
            "peer-reviewed",
            "laboratory",
        ],
    ),
    (
        "sports",
        &[
            "football",
            "soccer",
            "basketball",
            "tennis",
            "olympic",
            "championship",
            "tournament",
            "athlete",
            "match",
            "league",
            "world cup",
            "goal",
            "coach",
        ],
    ),
    (
        "technology",
        &[
            "artificial intelligence",
            "software",
            "cyber",
            "startup",
            "computing",
            "algorithm",
            "internet",
            "chip",
            "semiconductor",
            "robotics",
            "quantum",
            "blockchain",
            " ai ",
        ],
    ),
    (
        "world",
        &[
            "united nations",
            "summit",
            "treaty",
            "humanitarian",
            "refugee",
            "migration",
            "peacekeeping",
            "ambassador",
            "foreign affairs",
            "geopolitic",
        ],
    ),
];

/// Classify topics from article title and optional summary text.
///
/// Returns matching topic names in alphabetical order (matching the order of
/// `TOPIC_KEYWORDS` which is sorted), or an empty vec if no keywords match.
pub fn classify_topics(title: &str, summary: Option<&str>) -> Vec<String> {
    // Single allocation + in-place lowercase (all keywords are ASCII).
    let mut text = String::with_capacity(title.len() + summary.map_or(0, str::len) + 4);
    text.push(' ');
    text.push_str(title);
    if let Some(s) = summary {
        text.push(' ');
        text.push_str(s);
    }
    text.push(' ');
    text.make_ascii_lowercase();

    // TOPIC_KEYWORDS is in alphabetical order, so results are pre-sorted.
    TOPIC_KEYWORDS
        .iter()
        .filter(|(_, keywords)| keywords.iter().any(|kw| text.contains(kw)))
        .map(|(topic, _)| (*topic).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_technology_from_title() {
        let topics = classify_topics("New artificial intelligence model released", None);
        assert!(topics.contains(&"technology".to_owned()));
    }

    #[test]
    fn classifies_multiple_topics() {
        let topics = classify_topics("Election impacts economy as markets react", None);
        assert!(topics.contains(&"politics".to_owned()));
        assert!(topics.contains(&"business".to_owned()));
    }

    #[test]
    fn returns_empty_for_unclassifiable() {
        let topics = classify_topics("Lorem ipsum dolor sit amet", None);
        assert!(topics.is_empty());
    }

    #[test]
    fn case_insensitive() {
        let topics = classify_topics("PRESIDENT announces new LEGISLATION", None);
        assert!(topics.contains(&"politics".to_owned()));
    }

    #[test]
    fn classifies_from_summary_when_title_vague() {
        let topics = classify_topics(
            "Breaking news today",
            Some("Scientists at NASA discover new exoplanet"),
        );
        assert!(topics.contains(&"science".to_owned()));
    }

    #[test]
    fn results_are_sorted() {
        let topics =
            classify_topics("Military troops respond to climate disaster near parliament", None);
        assert!(topics.len() >= 2);
        let mut sorted = topics.clone();
        sorted.sort();
        assert_eq!(topics, sorted);
    }

    #[test]
    fn ai_keyword_requires_word_boundary() {
        // " ai " has spaces to avoid matching "said", "air", etc.
        let topics = classify_topics("The latest ai breakthrough", None);
        assert!(topics.contains(&"technology".to_owned()));
    }

    #[test]
    fn does_not_false_positive_on_substring() {
        // "said" should NOT match " ai "
        let topics = classify_topics("Officials said the deal was fair", None);
        assert!(!topics.contains(&"technology".to_owned()));
    }
}
