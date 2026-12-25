mod common;

use std::time::{Duration, SystemTime};

use common::{MockResponse, MockServer};
use futures_util::StreamExt;
use larpy_core::config::SecretString;
use larpy_core::models::{ChatMessage, Role, StreamEvent};
use larpy_core::provider::{ChatProvider, ChatRequest};
use larpy_core::LarpyError;
use larpy_provider::openai_compatible::OpenAICompatibleProvider;
use tokio_util::sync::CancellationToken;

const TEST_KEY: &str = "sk-test-secret-provider-key-123";

fn make_provider(server: &MockServer, timeout_ms: u64) -> OpenAICompatibleProvider {
    OpenAICompatibleProvider::from_parts(
        &server.base_url(),
        SecretString::new(TEST_KEY),
        Duration::from_millis(timeout_ms),
    )
    .unwrap()
}

fn request() -> ChatRequest {
    ChatRequest {
        model: "deepseek/deepseek-v4.1-flash-1214-free".into(),
        messages: vec![
            ChatMessage::new(Role::System, "Be concise."),
            ChatMessage::new(Role::User, "Hello"),
        ],
    }
}

async fn collect_stream(
    provider: &OpenAICompatibleProvider,
    request: ChatRequest,
    cancel: CancellationToken,
) -> (Vec<String>, Option<String>, Option<LarpyError>) {
    let mut stream = provider.stream_chat(request, cancel);
    let mut text = Vec::new();
    let mut finish = None;
    let mut error = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(StreamEvent::TextDelta { text: delta }) => text.push(delta),
            Ok(StreamEvent::StreamComplete { finish_reason }) => finish = finish_reason,
            Err(err) => {
                error = Some(err);
                break;
            }
        }
    }
    (text, finish, error)
}

#[tokio::test]
async fn streaming_request_shape_chunked_sse_and_done() {
    let response = MockResponse::sse("").chunks(
        vec![
            b"\xef\xbb\xbfdata: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n".to_vec(),
            b": keep-alive\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo \"},\"finish_reason\":null}]}\r\n\r\n".to_vec(),
            b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"choices\":[]}\n\ndata: [DONE]\n\n".to_vec(),
        ],
        Duration::from_millis(5),
    );
    let server = MockServer::start(response).await;
    let provider = make_provider(&server, 5000);
    let (text, finish, error) =
        collect_stream(&provider, request(), CancellationToken::new()).await;
    assert!(error.is_none(), "unexpected error {error:?}");
    assert_eq!(text, vec!["Hel", "lo "]);
    assert_eq!(finish.as_deref(), Some("stop"));
    let requests = server.take_requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/v1/chat/completions");
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some(format!("Bearer {TEST_KEY}").as_str())
    );
    assert_eq!(
        request.headers.get("accept").map(String::as_str),
        Some("text/event-stream")
    );
    let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
    assert_eq!(body["model"], "deepseek/deepseek-v4.1-flash-1214-free");
    assert_eq!(body["stream"], true);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["content"], "Hello");
}

#[tokio::test]
async fn multiline_sse_data_is_joined_before_json_parse() {
    let body =
        "data: {\"choices\":[{\"delta\":\ndata: {\"content\":\"split\"}}]}\n\ndata: [DONE]\n\n";
    let server = MockServer::start(MockResponse::sse(body)).await;
    let provider = make_provider(&server, 2000);
    let (text, finish, error) =
        collect_stream(&provider, request(), CancellationToken::new()).await;
    assert!(error.is_none(), "{error:?}");
    assert_eq!(text, vec!["split"]);
    assert!(finish.is_none());
}

#[tokio::test]
async fn cancellation_interrupts_an_inflight_stream() {
    let response = MockResponse::sse("").chunks(
        vec![
            b"data: {\"choices\":[{\"delta\":{\"content\":\"first\"}}]}\n\n".to_vec(),
            b"data: {\"choices\":[{\"delta\":{\"content\":\"never\"}}]}\n\n".to_vec(),
        ],
        Duration::from_millis(5000),
    );
    let server = MockServer::start(response).await;
    let provider = make_provider(&server, 30_000);
    let cancel = CancellationToken::new();
    let mut stream = provider.stream_chat(request(), cancel.clone());

    // Wait for the first delta deterministically, then cancel while the
    // provider is still open waiting for the next chunk.
    let first = tokio::time::timeout(Duration::from_secs(10), stream.next())
        .await
        .expect("first SSE delta should arrive")
        .expect("stream should yield")
        .expect("first event should be a delta");
    match first {
        StreamEvent::TextDelta { text } => assert_eq!(text, "first"),
        other => panic!("unexpected first event {other:?}"),
    }
    let started = std::time::Instant::now();
    cancel.cancel();
    let next = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .expect("cancellation should resolve promptly");
    match next {
        Some(Err(LarpyError::Cancelled)) => {}
        Some(Ok(StreamEvent::TextDelta { text })) => {
            panic!("unexpected delta after cancel: {text}")
        }
        Some(Ok(StreamEvent::StreamComplete { .. })) => {
            panic!("stream completed instead of reporting cancellation")
        }
        Some(Err(other)) => panic!("unexpected error after cancel: {other:?}"),
        None => panic!("stream ended without reporting cancellation"),
    }
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn pre_cancelled_token_cancels_immediately() {
    let server = MockServer::start(MockResponse::sse("data: [DONE]\n\n")).await;
    let provider = make_provider(&server, 1000);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let (text, _finish, error) = collect_stream(&provider, request(), cancel).await;
    assert!(text.is_empty());
    assert!(matches!(error, Some(LarpyError::Cancelled)));
}

#[tokio::test]
async fn timeout_while_waiting_for_headers_maps_to_connection_error() {
    let response =
        MockResponse::sse("data: [DONE]\n\n").delay_before_headers(Duration::from_secs(2));
    let server = MockServer::start(response).await;
    let provider = make_provider(&server, 150);
    let (_text, _finish, error) =
        collect_stream(&provider, request(), CancellationToken::new()).await;
    match error {
        Some(LarpyError::ProviderConnection(message)) => {
            assert!(message.contains("Timed out"));
        }
        other => panic!("unexpected error {other:?}"),
    }
}

#[tokio::test]
async fn auth_errors_redact_api_key_and_bearer_tokens() {
    let body = serde_json::json!({
        "error": {"message": format!("Invalid key {TEST_KEY} — Authorization: Bearer {TEST_KEY}")}
    });
    let server = MockServer::start(MockResponse::json(401, body)).await;
    let provider = make_provider(&server, 2000);
    let (_text, _finish, error) =
        collect_stream(&provider, request(), CancellationToken::new()).await;
    match error {
        Some(LarpyError::ProviderAuth(message)) => {
            assert!(message.contains("Authentication failed (HTTP 401)"));
            assert!(message.contains("[REDACTED]"));
            assert!(!message.contains(TEST_KEY));
        }
        other => panic!("unexpected error {other:?}"),
    }
    let debug = format!("{provider:?}");
    assert!(!debug.contains(TEST_KEY));
    assert!(debug.contains("REDACTED"));
}

#[tokio::test]
async fn rate_limit_retry_after_seconds_and_http_date() {
    let body = serde_json::json!({"error": {"message": "slow down"}});
    let server =
        MockServer::start(MockResponse::json(429, body.clone()).header("Retry-After", "7.5")).await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    match error {
        LarpyError::ProviderRateLimit {
            message,
            retry_after,
        } => {
            assert!(message.contains("Retry after 7.5 seconds."));
            assert!(message.contains("slow down"));
            assert_eq!(retry_after, Some(7.5));
        }
        other => panic!("unexpected error {other:?}"),
    }

    let future = SystemTime::now() + Duration::from_secs(30);
    let http_date = httpdate::fmt_http_date(future);
    let server =
        MockServer::start(MockResponse::json(429, body).header("Retry-After", http_date)).await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    match error {
        LarpyError::ProviderRateLimit { retry_after, .. } => {
            let seconds = retry_after.expect("parsed retry-after date");
            assert!((20.0..=31.0).contains(&seconds), "seconds={seconds}");
        }
        other => panic!("unexpected error {other:?}"),
    }
}

#[tokio::test]
async fn redirects_are_not_followed_and_http_errors_carry_safe_details() {
    let server =
        MockServer::start(MockResponse::text(302, "").header("Location", "https://evil.test"))
            .await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    match error {
        LarpyError::ProviderResponse(message) => {
            assert!(message.contains("unexpected redirect (HTTP 302)"));
            assert!(message.contains("LARPY_BASE_URL"));
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert_eq!(server.take_requests().len(), 1);

    let long_detail = format!("bad gateway {} {}", "x".repeat(400), TEST_KEY);
    let server = MockServer::start(MockResponse::text(502, long_detail)).await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    match error {
        LarpyError::ProviderHttp { status, message } => {
            assert_eq!(status, 502);
            assert!(message.contains("HTTP 502"));
            assert!(message.contains("[REDACTED]") || !message.contains(TEST_KEY));
            assert!(message.chars().count() < 400);
        }
        other => panic!("unexpected error {other:?}"),
    }
}

#[tokio::test]
async fn malformed_empty_incomplete_and_error_streams_are_distinguished() {
    // Malformed JSON chunk.
    let server = MockServer::start(MockResponse::sse("data: not-json\n\n")).await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    assert!(error.to_string().contains("malformed streaming response"));

    // Empty stream with [DONE].
    let server = MockServer::start(MockResponse::sse("data: [DONE]\n\n")).await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    assert!(error
        .to_string()
        .contains("empty or non-streaming response"));

    // Text delta then EOF without finish_reason or [DONE].
    let server = MockServer::start(MockResponse::sse(
        "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
    ))
    .await;
    let provider = make_provider(&server, 2000);
    let (text, _finish, error) =
        collect_stream(&provider, request(), CancellationToken::new()).await;
    assert_eq!(text, vec!["partial"]);
    let error = error.unwrap();
    assert!(error
        .to_string()
        .contains("ended before the response was complete"));

    // Non-SSE JSON error body.
    let server = MockServer::start(MockResponse::text(
        200,
        "{\"error\":{\"message\":\"model overloaded\"}}",
    ))
    .await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    assert!(error
        .to_string()
        .contains("error instead of an event stream"));
    assert!(error.to_string().contains("model overloaded"));

    // Error object inside an SSE chunk after a delta.
    let server = MockServer::start(MockResponse::sse(
        "data: {\"choices\":[{\"delta\":{\"content\":\"part\"}}]}\n\ndata: {\"error\":{\"message\":\"stream failed\"}}\n\n",
    ))
    .await;
    let provider = make_provider(&server, 2000);
    let (text, _finish, error) =
        collect_stream(&provider, request(), CancellationToken::new()).await;
    assert_eq!(text, vec!["part"]);
    let error = error.unwrap();
    assert!(error.to_string().contains("stream failed"));

    // Unsupported content format.
    let server = MockServer::start(MockResponse::sse(
        "data: {\"choices\":[{\"delta\":{\"content\":123}}]}\n\n",
    ))
    .await;
    let provider = make_provider(&server, 2000);
    let error = collect_stream(&provider, request(), CancellationToken::new())
        .await
        .2
        .unwrap();
    assert!(error.to_string().contains("unsupported format"));
}

#[tokio::test]
async fn connection_test_sends_real_minimal_completion_and_parses_result() {
    let body = serde_json::json!({
        "model": "resolved-model",
        "choices": [{"message": {"role": "assistant", "content": "  L.A.R.P.Y. online  "}}]
    });
    let server = MockServer::start(MockResponse::json(200, body)).await;
    let provider = make_provider(&server, 3000);
    let result = provider.test_connection("requested-model").await.unwrap();
    assert_eq!(result.model, "resolved-model");
    assert_eq!(result.reply, "L.A.R.P.Y. online");
    let requests = server.take_requests();
    assert_eq!(requests[0].path, "/v1/chat/completions");
    let body: serde_json::Value = serde_json::from_str(&requests[0].body).unwrap();
    assert_eq!(body["model"], "requested-model");
    assert_eq!(body["stream"], false);
    assert_eq!(body["max_tokens"], 128);
    assert!(body["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("L.A.R.P.Y. online"));
}

#[tokio::test]
async fn connection_test_handles_errors_and_invalid_responses() {
    let server = MockServer::start(MockResponse::json(
        200,
        serde_json::json!({"choices": [{"message": {"content": "   "}}]}),
    ))
    .await;
    let provider = make_provider(&server, 2000);
    let error = provider.test_connection("m").await.unwrap_err();
    assert!(error.to_string().contains("empty test response"));

    let server = MockServer::start(MockResponse::text(200, "not json")).await;
    let provider = make_provider(&server, 2000);
    let error = provider.test_connection("m").await.unwrap_err();
    assert!(error.to_string().contains("invalid JSON"));

    let server = MockServer::start(MockResponse::json(
        200,
        serde_json::json!({"error": {"message": format!("bad {TEST_KEY}")}}),
    ))
    .await;
    let provider = make_provider(&server, 2000);
    let error = provider.test_connection("m").await.unwrap_err();
    assert!(error.to_string().contains("[REDACTED]"));
    assert!(!error.to_string().contains(TEST_KEY));

    let server = MockServer::start(MockResponse::json(
        401,
        serde_json::json!({"error": {"message": "nope"}}),
    ))
    .await;
    let provider = make_provider(&server, 2000);
    let error = provider.test_connection("m").await.unwrap_err();
    assert!(matches!(error, LarpyError::ProviderAuth(_)));

    let response =
        MockResponse::json(200, serde_json::json!({})).delay_before_headers(Duration::from_secs(2));
    let server = MockServer::start(response).await;
    let provider = make_provider(&server, 120);
    let error = provider.test_connection("m").await.unwrap_err();
    assert!(error.to_string().contains("timed out"));
}

#[tokio::test]
async fn model_discovery_deduplicates_and_validates_payloads() {
    let body = serde_json::json!({
        "data": [
            {"id": "model-a"}, {"id": "model-b"}, {"id": "model-a"}, {"id": 5}, {"missing": true}
        ]
    });
    let server = MockServer::start(MockResponse::json(200, body)).await;
    let provider = make_provider(&server, 3000);
    let models = provider.list_models().await.unwrap();
    assert_eq!(models, vec!["model-a", "model-b"]);
    let requests = server.take_requests();
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/v1/models");
    assert_eq!(
        requests[0].headers.get("authorization").map(String::as_str),
        Some(format!("Bearer {TEST_KEY}").as_str())
    );

    let server = MockServer::start(MockResponse::json(200, serde_json::json!({"data": []}))).await;
    let provider = make_provider(&server, 2000);
    assert!(provider
        .list_models()
        .await
        .unwrap_err()
        .to_string()
        .contains("no model ids"));

    let server =
        MockServer::start(MockResponse::json(200, serde_json::json!({"models": []}))).await;
    let provider = make_provider(&server, 2000);
    assert!(provider
        .list_models()
        .await
        .unwrap_err()
        .to_string()
        .contains("missing the 'data' array"));

    let server = MockServer::start(MockResponse::text(200, "not json")).await;
    let provider = make_provider(&server, 2000);
    assert!(provider
        .list_models()
        .await
        .unwrap_err()
        .to_string()
        .contains("invalid model list"));

    let server = MockServer::start(
        MockResponse::json(429, serde_json::json!({"error": {"message": "later"}}))
            .header("Retry-After", "3"),
    )
    .await;
    let provider = make_provider(&server, 2000);
    let error = provider.list_models().await.unwrap_err();
    assert_eq!(error.retry_after(), Some(3.0));
}

#[test]
fn provider_construction_validates_configuration_and_redacts_debug() {
    assert!(OpenAICompatibleProvider::from_parts(
        "http://example.test/v1",
        SecretString::new(TEST_KEY),
        Duration::from_secs(5)
    )
    .is_err());
    assert!(OpenAICompatibleProvider::from_parts(
        "https://example.test/v1",
        SecretString::new("  "),
        Duration::from_secs(5)
    )
    .is_err());
    assert!(OpenAICompatibleProvider::from_parts(
        "https://example.test/v1",
        SecretString::new(TEST_KEY),
        Duration::ZERO
    )
    .is_err());
    let provider = OpenAICompatibleProvider::from_parts(
        "https://api.tokenrouter.com/v1/",
        SecretString::new(TEST_KEY),
        Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(provider.base_url(), "https://api.tokenrouter.com/v1");
    assert_eq!(provider.name(), "openai_compatible");
    assert!(provider.capabilities().supports_streaming);
    assert!(!provider.capabilities().supports_vision);
    assert!(!provider.capabilities().supports_reasoning);
    assert!(!format!("{provider:?}").contains(TEST_KEY));
    let router =
        larpy_provider::tokenrouter_provider(SecretString::new(TEST_KEY), Duration::from_secs(10))
            .unwrap();
    assert_eq!(router.base_url(), "https://api.tokenrouter.com/v1");
    assert_eq!(
        larpy_provider::DEFAULT_TOKENROUTER_MODEL,
        "deepseek/deepseek-v4.1-flash-1214-free"
    );
}
