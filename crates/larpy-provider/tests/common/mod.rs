//! Local mock HTTP server for provider tests. No external network is used.
#![allow(dead_code)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct MockResponse {
    pub status: u16,
    pub reason: &'static str,
    pub headers: Vec<(String, String)>,
    pub chunks: Vec<Vec<u8>>,
    pub chunk_delay: Duration,
    pub delay_before_headers: Duration,
}

impl MockResponse {
    pub fn new(status: u16) -> Self {
        Self {
            status,
            reason: status_reason(status),
            headers: Vec::new(),
            chunks: Vec::new(),
            chunk_delay: Duration::ZERO,
            delay_before_headers: Duration::ZERO,
        }
    }

    pub fn text(status: u16, body: impl Into<String>) -> Self {
        let mut response = Self::new(status);
        response.chunks.push(body.into().into_bytes());
        response
    }

    pub fn json(status: u16, body: serde_json::Value) -> Self {
        let mut response = Self::text(status, body.to_string());
        response
            .headers
            .push(("Content-Type".into(), "application/json".into()));
        response
    }

    pub fn sse(body: impl Into<String>) -> Self {
        let mut response = Self::text(200, body);
        response
            .headers
            .push(("Content-Type".into(), "text/event-stream".into()));
        response
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    pub fn chunks(mut self, chunks: Vec<Vec<u8>>, delay: Duration) -> Self {
        self.chunks = chunks;
        self.chunk_delay = delay;
        self
    }

    pub fn delay_before_headers(mut self, delay: Duration) -> Self {
        self.delay_before_headers = delay;
        self
    }
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        _ => "Status",
    }
}

pub struct MockServer {
    pub addr: SocketAddr,
    pub requests: Arc<Mutex<Vec<HttpRequest>>>,
    handle: JoinHandle<()>,
}

impl MockServer {
    pub async fn start(response: MockResponse) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let handle = tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut raw = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let Ok(read) = socket.read(&mut buffer).await else {
                    return;
                };
                if read == 0 {
                    return;
                }
                raw.extend_from_slice(&buffer[..read]);
                if let Some(header_end) = find_headers_end(&raw) {
                    let (head, rest) = raw.split_at(header_end);
                    let head_text = String::from_utf8_lossy(head);
                    let mut lines = head_text.lines();
                    let first = lines.next().unwrap_or_default();
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or_default().to_string();
                    let path = parts.next().unwrap_or_default().to_string();
                    let mut headers = HashMap::new();
                    for line in lines {
                        if let Some((name, value)) = line.split_once(':') {
                            headers
                                .insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                        }
                    }
                    let content_length = headers
                        .get("content-length")
                        .and_then(|value| value.parse::<usize>().ok())
                        .unwrap_or(0);
                    let body_start = header_end;
                    let mut body = rest.to_vec();
                    while body.len() < content_length {
                        let Ok(read) = socket.read(&mut buffer).await else {
                            return;
                        };
                        if read == 0 {
                            break;
                        }
                        body.extend_from_slice(&buffer[..read]);
                    }
                    let _ = body_start;
                    let body_text = String::from_utf8_lossy(
                        &body[..body.len().min(content_length.max(body.len()))],
                    )
                    .to_string();
                    captured.lock().unwrap().push(HttpRequest {
                        method,
                        path,
                        headers,
                        body: body_text,
                    });
                    break;
                }
            }
            if !response.delay_before_headers.is_zero() {
                tokio::time::sleep(response.delay_before_headers).await;
            }
            let mut head = format!(
                "HTTP/1.1 {} {}\r\nConnection: close\r\nContent-Type: text/event-stream\r\n",
                response.status, response.reason
            );
            for (name, value) in &response.headers {
                if name.eq_ignore_ascii_case("content-type") {
                    continue;
                }
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            if response
                .headers
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case("content-type"))
            {
                // Keep provided content type.
                if let Some((_, value)) = response
                    .headers
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case("content-type"))
                {
                    head = format!(
                        "HTTP/1.1 {} {}\r\nConnection: close\r\nContent-Type: {}\r\n",
                        response.status, response.reason, value
                    );
                    for (name, value) in &response.headers {
                        if name.eq_ignore_ascii_case("content-type") {
                            continue;
                        }
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                }
            }
            head.push_str("\r\n");
            if socket.write_all(head.as_bytes()).await.is_err() {
                return;
            }
            for chunk in response.chunks {
                if socket.write_all(&chunk).await.is_err() {
                    return;
                }
                let _ = socket.flush().await;
                if !response.chunk_delay.is_zero() {
                    tokio::time::sleep(response.chunk_delay).await;
                }
            }
            let _ = socket.shutdown().await;
        });
        Self {
            addr,
            requests,
            handle,
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}/v1", self.addr)
    }

    pub fn requests(&self) -> Vec<HttpRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub fn take_requests(&self) -> Vec<HttpRequest> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }

    pub fn abort(&self) {
        self.handle.abort();
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

fn find_headers_end(raw: &[u8]) -> Option<usize> {
    raw.windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|pos| pos + 4)
}
