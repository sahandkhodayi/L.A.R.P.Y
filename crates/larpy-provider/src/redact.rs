//! Safe error-detail sanitization (redacts API keys and bearer tokens).

use std::sync::OnceLock;

use regex::Regex;

const MAX_DETAIL_LENGTH: usize = 300;

fn bearer_regex() -> &'static Regex {
    static BEARER: OnceLock<Regex> = OnceLock::new();
    BEARER.get_or_init(|| {
        Regex::new(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]+")
            .expect("static bearer-token regex must compile")
    })
}

/// Remove secrets, collapse whitespace and truncate provider error details.
pub fn sanitize_detail(text: &str, api_key: &str) -> String {
    let mut cleaned = if api_key.is_empty() {
        text.to_string()
    } else {
        text.replace(api_key, "[REDACTED]")
    };
    cleaned = bearer_regex()
        .replace_all(&cleaned, "Bearer [REDACTED]")
        .into_owned();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > MAX_DETAIL_LENGTH {
        let truncated: String = collapsed.chars().take(MAX_DETAIL_LENGTH - 1).collect();
        format!("{}…", truncated.trim_end())
    } else {
        collapsed
    }
}

/// Truncate a user-visible reply snippet safely.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}
