/// Maximum number of values accepted from a single CSV query parameter.
const MAX_CSV_VALUES: usize = 50;

/// Maximum length of an individual value within a CSV query parameter.
const MAX_CSV_VALUE_LEN: usize = 64;

/// Parse a comma-separated query parameter into a `Vec<String>`.
///
/// Caps at [`MAX_CSV_VALUES`] elements and [`MAX_CSV_VALUE_LEN`] characters
/// per element to prevent unbounded allocation from malicious input.
#[must_use]
pub fn parse_csv(value: Option<&str>) -> Option<Vec<String>> {
    value.map(|s| {
        s.split(',')
            .take(MAX_CSV_VALUES)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty() && v.len() <= MAX_CSV_VALUE_LEN)
            .map(|v| v.to_string())
            .collect()
    })
}
