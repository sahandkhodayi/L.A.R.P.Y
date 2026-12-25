use larpy_provider::redact::sanitize_detail;
use larpy_provider::sse::SseParser;

#[test]
fn sse_parser_handles_split_utf8_lines_crlf_comments_and_multiline_data() {
    let mut parser = SseParser::new();
    let full = "\u{feff}: comment\r\nevent: message\r\ndata: first line\r\ndata: second line\r\n\r\ndata: {\"text\":\"héllo\"}\n\n";
    let bytes = full.as_bytes();
    let mut payloads = Vec::new();
    for chunk in bytes.chunks(3) {
        payloads.extend(parser.push(chunk));
    }
    payloads.extend(parser.finish());
    assert_eq!(
        payloads,
        vec![
            "first line\nsecond line".to_string(),
            "{\"text\":\"héllo\"}".to_string()
        ]
    );
    assert!(parser.saw_data());
    assert!(parser.probe_lines().is_empty());
}

#[test]
fn sse_parser_exposes_probe_for_non_sse_error_body() {
    let mut parser = SseParser::new();
    let mut payloads = parser.push(b"{\"error\":{\"message\":\"bad\"}}");
    payloads.extend(parser.finish());
    assert!(payloads.is_empty());
    assert!(!parser.saw_data());
    assert!(parser.probe_lines().join("").contains("bad"));
}

#[test]
fn sanitize_detail_redacts_keys_bearer_tokens_and_truncates() {
    let key = "sk-super-secret";
    let raw = format!(
        "Authorization: Bearer abc.def-123 key={key}   extra\nline {}",
        "z".repeat(400)
    );
    let cleaned = sanitize_detail(&raw, key);
    assert!(!cleaned.contains(key));
    assert!(cleaned.contains("[REDACTED]"));
    assert!(!cleaned.contains('\n'));
    assert!(cleaned.chars().count() <= 300);
}
