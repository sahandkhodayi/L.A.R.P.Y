//! OpenAI-compatible chat-completions adapter with SSE streaming.

use std::fmt;
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, AUTHORIZATION, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

use larpy_core::config::{validate_api_key, validate_base_url, SecretString};
use larpy_core::models::{ConnectionTestResult, ProviderCapabilities, StreamEvent};
use larpy_core::provider::{ChatProvider, ChatRequest, ProviderStream};
use larpy_core::LarpyError;

use crate::redact::{sanitize_detail, truncate_chars};
use crate::sse::SseParser;

const MAX_BODY_BYTES: usize = 8192;
const MAX_STREAM_CHUNK_BYTES: usize = 1024 * 1024;
const MAX_MODELS: usize = 300;

#[derive(Clone)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: SecretString,
    pub timeout: Duration,
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &"[REDACTED]")
            .field("timeout", &self.timeout)
            .finish()
    }
}

pub struct OpenAICompatibleProvider {
    base_url: String,
    api_key: SecretString,
    timeout: Duration,
    client: Client,
    capabilities: ProviderCapabilities,
}

impl fmt::Debug for OpenAICompatibleProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAICompatibleProvider")
            .field("base_url", &self.base_url)
            .field("api_key", &"[REDACTED]")
            .field("timeout", &self.timeout)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StreamChunk {
    text: String,
    finish_reason: Option<String>,
}

fn try_parse_json(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok()
}

fn error_message_from_payload(payload: &Value) -> Option<String> {
    let object = payload.as_object()?;
    if let Some(error) = object.get("error") {
        if let Some(error_object) = error.as_object() {
            for key in ["message", "detail", "code"] {
                if let Some(value) = error_object.get(key).and_then(Value::as_str) {
                    if !value.trim().is_empty() {
                        return Some(value.to_string());
                    }
                }
            }
        } else if let Some(value) = error.as_str() {
            if !value.trim().is_empty() {
                return Some(value.to_string());
            }
        }
    }
    for key in ["message", "detail"] {
        if let Some(value) = object.get(key).and_then(Value::as_str) {
            if !value.trim().is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn error_is_truthy(payload: &Value) -> bool {
    match payload.get("error") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        Some(_) => true,
    }
}

fn parse_retry_after(value: Option<&str>) -> Option<f64> {
    let raw = value?.trim();
    if let Ok(seconds) = raw.parse::<f64>() {
        return if seconds.is_finite() {
            Some(seconds.max(0.0))
        } else {
            None
        };
    }
    let retry_at = httpdate::parse_http_date(raw).ok()?;
    let seconds = retry_at
        .duration_since(SystemTime::now())
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0);
    Some(seconds.max(0.0))
}

fn map_reqwest_error(error: &reqwest::Error) -> LarpyError {
    if error.is_timeout() {
        LarpyError::ProviderConnection(
            "Timed out while waiting for the provider response. Please try again.".into(),
        )
    } else if error.is_decode() || error.is_body() {
        LarpyError::ProviderResponse("Could not decode the provider response.".into())
    } else {
        LarpyError::ProviderConnection(
            "Network error while communicating with the provider. Check your connection and try again.".into(),
        )
    }
}

fn parse_stream_chunk(data: &str, api_key: &str) -> Result<StreamChunk, LarpyError> {
    let Some(parsed) = try_parse_json(data) else {
        return Err(LarpyError::ProviderResponse(
            "Provider sent a malformed streaming response.".into(),
        ));
    };
    if !parsed.is_object() {
        return Err(LarpyError::ProviderResponse(
            "Provider sent an unexpected streaming response.".into(),
        ));
    }
    if error_is_truthy(&parsed) {
        let detail = error_message_from_payload(&parsed)
            .map(|message| sanitize_detail(&message, api_key))
            .unwrap_or_else(|| "unknown error".into());
        return Err(LarpyError::ProviderResponse(format!(
            "Provider reported an error during streaming: {detail}"
        )));
    }
    let Some(choices) = parsed.get("choices").and_then(Value::as_array) else {
        return Err(LarpyError::ProviderResponse(
            "Provider response is missing the 'choices' list.".into(),
        ));
    };
    let Some(choice) = choices.first() else {
        // Final usage-only chunk with an empty choices list.
        return Ok(StreamChunk {
            text: String::new(),
            finish_reason: None,
        });
    };
    let Some(choice_object) = choice.as_object() else {
        return Err(LarpyError::ProviderResponse(
            "Provider sent a malformed choice entry.".into(),
        ));
    };
    let Some(delta) = choice_object.get("delta").and_then(Value::as_object) else {
        return Err(LarpyError::ProviderResponse(
            "Provider sent a non-streaming or malformed chunk.".into(),
        ));
    };
    let text = match delta.get("content") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(_) => {
            return Err(LarpyError::ProviderResponse(
                "Provider sent message content in an unsupported format.".into(),
            ))
        }
    };
    let finish_reason = match choice_object.get("finish_reason") {
        None | Some(Value::Null) => None,
        Some(Value::String(reason)) => {
            let trimmed = reason.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(_) => {
            return Err(LarpyError::ProviderResponse(
                "Provider sent an invalid finish reason.".into(),
            ))
        }
    };
    Ok(StreamChunk {
        text,
        finish_reason,
    })
}

fn error_for_status(
    status: StatusCode,
    retry_after_header: Option<&str>,
    detail: &str,
    api_key: &str,
) -> LarpyError {
    let code = status.as_u16();
    let suffix = if detail.is_empty() {
        String::new()
    } else {
        format!(" Provider detail: {detail}")
    };
    if code == 401 || code == 403 {
        LarpyError::ProviderAuth(format!(
            "Authentication failed (HTTP {code}). Check LARPY_API_KEY and provider settings.{suffix}"
        ))
    } else if code == 429 {
        let retry_after = parse_retry_after(retry_after_header);
        let wait = retry_after
            .map(|seconds| format!(" Retry after {} seconds.", format_seconds(seconds)))
            .unwrap_or_default();
        LarpyError::ProviderRateLimit {
            message: format!("HTTP {code}.{wait}{suffix}"),
            retry_after,
        }
    } else if (300..400).contains(&code) {
        LarpyError::ProviderResponse(format!(
            "Provider returned an unexpected redirect (HTTP {code}). Check LARPY_BASE_URL.{suffix}"
        ))
    } else {
        let _ = api_key;
        LarpyError::ProviderHttp {
            status: code,
            message: format!("HTTP {code}.{suffix}"),
        }
    }
}

fn format_seconds(value: f64) -> String {
    if (value.fract()).abs() < f64::EPSILON {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

fn detail_from_body(body: &[u8], api_key: &str) -> String {
    let text = String::from_utf8_lossy(&body[..body.len().min(MAX_BODY_BYTES)]);
    let payload = try_parse_json(&text);
    let detail = payload
        .as_ref()
        .and_then(error_message_from_payload)
        .unwrap_or_else(|| text.to_string());
    sanitize_detail(&detail, api_key)
}

async fn read_body_limited(response: reqwest::Response, timeout: Duration) -> Vec<u8> {
    let mut stream = response.bytes_stream();
    let mut collected = Vec::new();
    loop {
        let next = tokio::time::timeout(timeout, stream.next()).await;
        match next {
            Ok(Some(Ok(chunk))) => {
                let remaining = MAX_BODY_BYTES.saturating_sub(collected.len());
                if remaining > 0 {
                    collected.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
                }
                if collected.len() >= MAX_BODY_BYTES {
                    break;
                }
            }
            _ => break,
        }
    }
    collected
}

impl OpenAICompatibleProvider {
    pub fn new(config: ProviderConfig) -> Result<Self, LarpyError> {
        let base_url = validate_base_url(&config.base_url)?;
        let key = validate_api_key(config.api_key.expose_secret())?;
        if config.timeout.is_zero() {
            return Err(LarpyError::Config(
                "Provider request timeout must be greater than zero.".into(),
            ));
        }
        let connect_timeout = config
            .timeout
            .min(Duration::from_secs(15))
            .max(Duration::from_millis(100));
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(connect_timeout)
            .user_agent(concat!("LARPY/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| {
                LarpyError::ProviderConnection(format!(
                    "Could not initialize the HTTP client: {}",
                    error.without_url()
                ))
            })?;
        Ok(Self {
            base_url,
            api_key: SecretString::new(key),
            timeout: config.timeout,
            client,
            capabilities: ProviderCapabilities::text_only_streaming(),
        })
    }

    pub fn from_parts(
        base_url: &str,
        api_key: SecretString,
        timeout: Duration,
    ) -> Result<Self, LarpyError> {
        Self::new(ProviderConfig {
            base_url: base_url.to_string(),
            api_key,
            timeout,
        })
    }

    fn api_key_value(&self) -> &str {
        self.api_key.expose_secret()
    }

    fn stream_url(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    fn models_url(&self) -> String {
        format!("{}/models", self.base_url)
    }
}

#[async_trait]
impl ChatProvider for OpenAICompatibleProvider {
    fn name(&self) -> &str {
        "openai_compatible"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        // The configured TokenRouter free route is text-only; never imply vision.
        self.capabilities
    }

    fn stream_chat(&self, request: ChatRequest, cancel: CancellationToken) -> ProviderStream {
        let (tx, rx) = mpsc::channel::<Result<StreamEvent, LarpyError>>(32);
        let client = self.client.clone();
        let url = self.stream_url();
        let api_key = self.api_key.clone();
        let timeout = self.timeout;
        tokio::spawn(async move {
            run_stream(client, url, api_key, timeout, request, cancel, tx).await;
        });
        Box::pin(ReceiverStream::new(rx))
    }

    async fn test_connection(&self, model: &str) -> Result<ConnectionTestResult, LarpyError> {
        let url = self.stream_url();
        let payload = json!({
            "model": model,
            "messages": [{"role": "user", "content": "Reply with exactly: L.A.R.P.Y. online"}],
            "max_tokens": 128,
            "stream": false
        });
        let started = Instant::now();
        let request_future = self
            .client
            .post(&url)
            .header(AUTHORIZATION, format!("Bearer {}", self.api_key_value()))
            .header(ACCEPT, "application/json")
            .json(&payload)
            .send();
        let response = match tokio::time::timeout(self.timeout, request_future).await {
            Err(_) => {
                return Err(LarpyError::ProviderConnection(
                    "Connection test timed out while waiting for the provider. Please try again."
                        .into(),
                ))
            }
            Ok(Err(error)) => {
                return Err(if error.is_timeout() {
                    LarpyError::ProviderConnection(
                        "Connection test timed out while waiting for the provider. Please try again."
                            .into(),
                    )
                } else {
                    LarpyError::ProviderConnection(
                        "Network error during the connection test. Check your connection and base URL."
                            .into(),
                    )
                })
            }
            Ok(Ok(response)) => response,
        };
        let status = response.status();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = match tokio::time::timeout(self.timeout, response.bytes()).await {
            Err(_) => {
                return Err(LarpyError::ProviderConnection(
                    "Connection test timed out while reading the provider response.".into(),
                ))
            }
            Ok(Err(error)) => return Err(map_reqwest_error(&error)),
            Ok(Ok(bytes)) => bytes.to_vec(),
        };
        if !status.is_success() {
            let detail = detail_from_body(&body, self.api_key_value());
            return Err(error_for_status(
                status,
                retry_after.as_deref(),
                &detail,
                self.api_key_value(),
            ));
        }
        let latency_ms = started.elapsed().as_millis() as u64;
        let body_text = String::from_utf8_lossy(&body);
        let Some(payload_json) = try_parse_json(&body_text) else {
            return Err(LarpyError::ProviderResponse(
                "Provider returned invalid JSON for the connection test.".into(),
            ));
        };
        if error_is_truthy(&payload_json) {
            let detail = error_message_from_payload(&payload_json)
                .map(|message| sanitize_detail(&message, self.api_key_value()))
                .unwrap_or_else(|| "unknown error".into());
            return Err(LarpyError::ProviderResponse(format!(
                "Provider reported an error: {detail}"
            )));
        }
        let content = payload_json
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .and_then(|choice| choice.get("message"))
            .and_then(|message| message.get("content"))
            .and_then(Value::as_str);
        let Some(content) = content.filter(|text| !text.trim().is_empty()) else {
            return Err(LarpyError::ProviderResponse(
                "Provider returned an empty test response. The model may be unavailable or may require a higher output token limit.".into(),
            ));
        };
        let resolved_model = payload_json
            .get("model")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .unwrap_or(model);
        Ok(ConnectionTestResult {
            model: resolved_model.to_string(),
            reply: truncate_chars(
                &sanitize_detail(content.trim(), self.api_key_value()),
                160,
            ),
            latency_ms,
        })
    }

    async fn list_models(&self) -> Result<Vec<String>, LarpyError> {
        let url = self.models_url();
        let request_future = self
            .client
            .get(&url)
            .header(AUTHORIZATION, format!("Bearer {}", self.api_key_value()))
            .header(ACCEPT, "application/json")
            .send();
        let response = match tokio::time::timeout(self.timeout, request_future).await {
            Err(_) => {
                return Err(LarpyError::ProviderConnection(
                    "Connection timed out while loading models from the provider.".into(),
                ))
            }
            Ok(Err(error)) => {
                return Err(if error.is_timeout() {
                    LarpyError::ProviderConnection(
                        "Connection timed out while loading models from the provider.".into(),
                    )
                } else {
                    LarpyError::ProviderConnection(
                        "Network error while loading models from the provider.".into(),
                    )
                })
            }
            Ok(Ok(response)) => response,
        };
        let status = response.status();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = match tokio::time::timeout(self.timeout, response.bytes()).await {
            Err(_) => {
                return Err(LarpyError::ProviderConnection(
                    "Connection timed out while loading models from the provider.".into(),
                ))
            }
            Ok(Err(error)) => return Err(map_reqwest_error(&error)),
            Ok(Ok(bytes)) => bytes.to_vec(),
        };
        if !status.is_success() {
            let detail = detail_from_body(&body, self.api_key_value());
            return Err(error_for_status(
                status,
                retry_after.as_deref(),
                &detail,
                self.api_key_value(),
            ));
        }
        let body_text = String::from_utf8_lossy(&body);
        let Some(payload) = try_parse_json(&body_text) else {
            return Err(LarpyError::ProviderResponse(
                "Provider returned an invalid model list.".into(),
            ));
        };
        let Some(entries) = payload.get("data").and_then(Value::as_array) else {
            return Err(LarpyError::ProviderResponse(
                "Provider model list is missing the 'data' array.".into(),
            ));
        };
        let mut model_ids = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for entry in entries {
            if let Some(model_id) = entry.get("id").and_then(Value::as_str) {
                if !model_id.is_empty() && seen.insert(model_id.to_string()) {
                    model_ids.push(model_id.to_string());
                }
            }
            if model_ids.len() >= MAX_MODELS {
                break;
            }
        }
        if model_ids.is_empty() {
            return Err(LarpyError::ProviderResponse(
                "Provider returned no model ids.".into(),
            ));
        }
        Ok(model_ids)
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_stream(
    client: Client,
    url: String,
    api_key: SecretString,
    timeout: Duration,
    request: ChatRequest,
    cancel: CancellationToken,
    tx: mpsc::Sender<Result<StreamEvent, LarpyError>>,
) {
    let key = api_key.expose_secret().to_string();
    let messages: Vec<Value> = request
        .messages
        .iter()
        .map(|message| json!({"role": message.role.as_str(), "content": message.content}))
        .collect();
    let payload = json!({
        "model": request.model,
        "messages": messages,
        "stream": true
    });
    let send_future = client
        .post(&url)
        .header(AUTHORIZATION, format!("Bearer {key}"))
        .header(ACCEPT, "text/event-stream")
        .json(&payload)
        .send();
    let response = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = tx.send(Err(LarpyError::Cancelled)).await;
            return;
        }
        result = tokio::time::timeout(timeout, send_future) => match result {
            Err(_) => {
                let _ = tx.send(Err(LarpyError::ProviderConnection(
                    "Timed out while waiting for the provider response. Please try again.".into(),
                ))).await;
                return;
            }
            Ok(Err(error)) => {
                let _ = tx.send(Err(map_reqwest_error(&error))).await;
                return;
            }
            Ok(Ok(response)) => response,
        }
    };
    let status = response.status();
    if !status.is_success() {
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = read_body_limited(response, timeout).await;
        let detail = detail_from_body(&body, &key);
        let error = error_for_status(status, retry_after.as_deref(), &detail, &key);
        let _ = tx.send(Err(error)).await;
        return;
    }

    let mut byte_stream = response.bytes_stream();
    let mut parser = SseParser::new();
    let mut received_text = false;
    let mut finish_reason: Option<String> = None;
    let mut saw_done = false;

    'outer: loop {
        let chunk_result = tokio::select! {
            _ = cancel.cancelled() => {
                let _ = tx.send(Err(LarpyError::Cancelled)).await;
                return;
            }
            result = tokio::time::timeout(timeout, byte_stream.next()) => match result {
                Err(_) => {
                    let _ = tx.send(Err(LarpyError::ProviderConnection(
                        "Timed out while waiting for the provider response. Please try again.".into(),
                    ))).await;
                    return;
                }
                Ok(None) => break,
                Ok(Some(Err(error))) => {
                    let error = if error.is_timeout() {
                        LarpyError::ProviderConnection(
                            "Timed out while waiting for the provider response. Please try again.".into(),
                        )
                    } else {
                        map_reqwest_error(&error)
                    };
                    let _ = tx.send(Err(error)).await;
                    return;
                }
                Ok(Some(Ok(bytes))) => bytes,
            }
        };
        if chunk_result.len() > MAX_STREAM_CHUNK_BYTES {
            let _ = tx
                .send(Err(LarpyError::ProviderResponse(
                    "Provider sent an unexpectedly large streaming chunk.".into(),
                )))
                .await;
            return;
        }
        let payloads = parser.push(&chunk_result);
        for data in payloads {
            if data.trim() == "[DONE]" {
                saw_done = true;
                break 'outer;
            }
            let chunk = match parse_stream_chunk(&data, &key) {
                Ok(chunk) => chunk,
                Err(error) => {
                    let _ = tx.send(Err(error)).await;
                    return;
                }
            };
            if chunk.finish_reason.is_some() {
                finish_reason = chunk.finish_reason;
            }
            if !chunk.text.is_empty() {
                received_text = true;
                if tx
                    .send(Ok(StreamEvent::TextDelta { text: chunk.text }))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    }

    if !saw_done {
        let payloads = parser.finish();
        'finish: for data in payloads {
            if data.trim() == "[DONE]" {
                saw_done = true;
                break 'finish;
            }
            let chunk = match parse_stream_chunk(&data, &key) {
                Ok(chunk) => chunk,
                Err(error) => {
                    let _ = tx.send(Err(error)).await;
                    return;
                }
            };
            if chunk.finish_reason.is_some() {
                finish_reason = chunk.finish_reason;
            }
            if !chunk.text.is_empty() {
                received_text = true;
                if tx
                    .send(Ok(StreamEvent::TextDelta { text: chunk.text }))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    }

    if !received_text {
        let error_detail = {
            let text = parser.probe_lines().join("\n");
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                try_parse_json(trimmed)
                    .as_ref()
                    .and_then(error_message_from_payload)
                    .map(|detail| sanitize_detail(&detail, &key))
            }
        };
        let error = if let Some(detail) = error_detail {
            LarpyError::ProviderResponse(format!(
                "Provider returned an error instead of an event stream: {detail}"
            ))
        } else {
            LarpyError::ProviderResponse(
                "The provider returned an empty or non-streaming response. If you are using a reasoning model, try a higher output token limit.".into(),
            )
        };
        let _ = tx.send(Err(error)).await;
        return;
    }
    if !saw_done && finish_reason.is_none() {
        let _ = tx
            .send(Err(LarpyError::ProviderResponse(
                "The provider stream ended before the response was complete.".into(),
            )))
            .await;
        return;
    }
    let _ = tx
        .send(Ok(StreamEvent::StreamComplete { finish_reason }))
        .await;
}

impl OpenAICompatibleProvider {
    pub fn base_url(&self) -> &str {
        &self.base_url
    }
}
