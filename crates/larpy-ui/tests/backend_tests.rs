//! End-to-end backend worker integration tests with a local mock HTTP server.
//! No external network, API key, or display is required.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use larpy_core::config::Settings;
use larpy_core::preferences::AppPreferences;
use larpy_ui::backend::{BackendHandle, Command, UiEvent};
use larpy_ui::backend::{ConversationSnapshot, ReaderDocumentPayload};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "larpy-backend-{}-{}-{}",
        name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn start_mock_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(|| {});
    let _ = handler;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || handle_connection(stream));
        }
    });
    format!("http://127.0.0.1:{}/v1", addr.port())
}

fn read_request(stream: &mut TcpStream) -> (String, String, String) {
    let mut raw = Vec::new();
    let mut buffer = [0u8; 4096];
    let header_end = loop {
        let Ok(read) = stream.read(&mut buffer) else {
            return (String::new(), String::new(), String::new());
        };
        if read == 0 {
            return (String::new(), String::new(), String::new());
        }
        raw.extend_from_slice(&buffer[..read]);
        if let Some(position) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
    };
    let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or_default().to_string();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = raw[header_end..].to_vec();
    while body.len() < content_length {
        let Ok(read) = stream.read(&mut buffer) else {
            break;
        };
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read]);
    }
    let body_text =
        String::from_utf8_lossy(&body[..body.len().min(content_length.max(body.len()))])
            .to_string();
    (method, path, body_text)
}

fn handle_connection(mut stream: TcpStream) {
    let (method, path, body) = read_request(&mut stream);
    if method.is_empty() {
        return;
    }
    let payload: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
    let is_stream = payload.get("stream").and_then(serde_json::Value::as_bool) == Some(true);
    if method == "GET" && path.ends_with("/models") {
        let body = r#"{"data":[{"id":"model-a"},{"id":"model-b"}]}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        return;
    }
    if !is_stream {
        let body = r#"{"model":"model-a","choices":[{"message":{"role":"assistant","content":"L.A.R.P.Y. online"}}]}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
        return;
    }
    let prompt = payload
        .get("messages")
        .and_then(|messages| messages.as_array())
        .and_then(|messages| messages.last())
        .and_then(|message| message.get("content"))
        .and_then(|content| content.as_str())
        .unwrap_or("");
    let headers = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n";
    if stream.write_all(headers.as_bytes()).is_err() {
        return;
    }
    if prompt.contains("SLOW") {
        let first = "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n";
        let _ = stream.write_all(first.as_bytes());
        let _ = stream.flush();
        thread::sleep(Duration::from_secs(3));
        return;
    }
    let chunks = [
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"from mock.\"},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n",
    ];
    for chunk in chunks {
        if stream.write_all(chunk.as_bytes()).is_err() {
            return;
        }
        let _ = stream.flush();
        thread::sleep(Duration::from_millis(5));
    }
}

fn drain_until<F>(handle: &BackendHandle, timeout: Duration, mut done: F) -> Vec<UiEvent>
where
    F: FnMut(&UiEvent) -> bool,
{
    let started = Instant::now();
    let mut collected = Vec::new();
    loop {
        for event in handle.drain_events() {
            let is_done = done(&event);
            collected.push(event);
            if is_done {
                return collected;
            }
        }
        if started.elapsed() > timeout {
            panic!("timed out waiting for backend event; collected={collected:?}");
        }
        thread::sleep(Duration::from_millis(15));
    }
}

fn make_settings(db_path: PathBuf, base_url: &str) -> (Settings, HashMap<String, String>) {
    let mut env = HashMap::new();
    env.insert("LARPY_API_KEY".into(), "sk-test-backend-key".into());
    env.insert("LARPY_BASE_URL".into(), base_url.into());
    env.insert("LARPY_MODEL".into(), "model-a".into());
    env.insert(
        "LARPY_DB_PATH".into(),
        db_path.to_string_lossy().to_string(),
    );
    let settings = Settings::from_env_map(&env).unwrap();
    (settings, env)
}

fn tiny_png() -> Vec<u8> {
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(3, 2, Rgb([40, 160, 140])));
    let mut buffer = std::io::Cursor::new(Vec::new());
    image.write_to(&mut buffer, ImageFormat::Png).unwrap();
    buffer.into_inner()
}

#[test]
fn backend_streams_persists_restarts_reader_and_cancels() {
    let dir = temp_dir("flow");
    let db_path = dir.join("larpy.db");
    let base_url = start_mock_server();
    let (settings, env) = make_settings(db_path.clone(), &base_url);

    let handle = BackendHandle::spawn(settings.clone(), env.clone());
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(event, UiEvent::Bootstrapped(_))
    });
    let bootstrap = events
        .iter()
        .find_map(|event| match event {
            UiEvent::Bootstrapped(bootstrap) => Some(bootstrap.clone()),
            _ => None,
        })
        .unwrap();
    assert!(bootstrap.settings.credentials_configured);
    assert!(bootstrap.messages.is_empty());

    // Streaming turn persists both messages.
    assert!(handle.send(Command::SendMessage("Hello".into())));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(
            event,
            UiEvent::TurnComplete { .. } | UiEvent::TurnFailed { .. }
        )
    });
    let snapshot: ConversationSnapshot = events
        .iter()
        .find_map(|event| match event {
            UiEvent::TurnComplete { snapshot, .. } => Some(snapshot.clone()),
            _ => None,
        })
        .expect("turn should complete successfully");
    assert_eq!(snapshot.messages.len(), 2);
    assert_eq!(snapshot.messages[0].content, "Hello");
    assert_eq!(snapshot.messages[1].content, "Hello from mock.");
    assert_eq!(snapshot.conversations.len(), 1);
    let streamed: String = events
        .iter()
        .filter_map(|event| match event {
            UiEvent::TextDelta { delta, .. } => Some(delta.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(streamed, "Hello from mock.");

    // Real connection diagnostics and discovery against the mock provider.
    assert!(handle.send(Command::TestConnection {
        base_url: base_url.clone(),
        model: "model-a".into(),
    }));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(event, UiEvent::ConnectionTestFinished(_))
    });
    let test_result = events
        .iter()
        .find_map(|event| match event {
            UiEvent::ConnectionTestFinished(result) => Some(result.clone()),
            _ => None,
        })
        .unwrap();
    assert!(
        test_result.is_ok(),
        "connection test failed: {test_result:?}"
    );
    assert_eq!(test_result.unwrap().reply, "L.A.R.P.Y. online");

    assert!(handle.send(Command::ListModels {
        base_url: base_url.clone(),
        model: "model-a".into(),
    }));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(event, UiEvent::ModelsDiscovered { .. })
    });
    let models = events
        .iter()
        .find_map(|event| match event {
            UiEvent::ModelsDiscovered { models, error, .. } => {
                assert!(error.is_none());
                Some(models.clone())
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(models, vec!["model-a", "model-b"]);

    // Reader import (local preview), edit/save and delete.
    let image_path = dir.join("page.png");
    std::fs::write(&image_path, tiny_png()).unwrap();
    assert!(handle.send(Command::ImportImage(
        image_path.to_string_lossy().to_string()
    )));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(event, UiEvent::ReaderDocument(_))
    });
    let document: ReaderDocumentPayload = events
        .iter()
        .find_map(|event| match event {
            UiEvent::ReaderDocument(document) => Some((**document).clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(document.record.source_kind, "image_file");
    assert!(document
        .preview_png
        .as_ref()
        .map(|bytes| !bytes.is_empty())
        .unwrap_or(false));
    let extraction_id = document.record.id;
    assert!(handle.send(Command::SaveExtraction {
        id: extraction_id,
        markdown: "Edited notes $x^2$".into(),
    }));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(event, UiEvent::ReaderDocument(_))
    });
    let saved = events
        .iter()
        .find_map(|event| match event {
            UiEvent::ReaderDocument(document) => Some(document.record.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(saved.markdown, "Edited notes $x^2$");
    assert!(saved.image_path.is_some());
    assert!(handle.send(Command::DeleteExtraction(extraction_id)));
    drain_until(
        &handle,
        Duration::from_secs(5),
        |event| matches!(event, UiEvent::ReaderDocumentDeleted(id) if *id == extraction_id),
    );

    // Save preferences from the UI command path.
    let preferences = AppPreferences {
        theme: "amber".into(),
        voice_consent: true,
        stt_language: "fa-IR".into(),
        reduced_motion: true,
        ..Default::default()
    };
    assert!(handle.send(Command::SavePreferences(preferences.clone())));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(event, UiEvent::PreferencesSaved(_))
    });
    let saved_preferences = events
        .iter()
        .find_map(|event| match event {
            UiEvent::PreferencesSaved(prefs) => Some(prefs.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(saved_preferences.theme, "amber");
    assert!(saved_preferences.voice_consent);
    assert_eq!(saved_preferences.stt_language, "fa-IR");

    // Restart: conversation and preferences persist across backend restart.
    drop(handle);
    {
        let reopened = larpy_storage::SqliteStore::open(&db_path).unwrap();
        assert_eq!(reopened.schema_version().unwrap(), 4);
    }
    let handle = BackendHandle::spawn(settings, env);
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(event, UiEvent::Bootstrapped(_))
    });
    let bootstrap = events
        .iter()
        .find_map(|event| match event {
            UiEvent::Bootstrapped(bootstrap) => Some(bootstrap.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(bootstrap.preferences.theme, "amber");
    assert_eq!(bootstrap.preferences.stt_language, "fa-IR");
    assert_eq!(bootstrap.messages.len(), 2);
    assert_eq!(bootstrap.messages[0].content, "Hello");
    assert_eq!(bootstrap.messages[1].content, "Hello from mock.");

    // Cancellation keeps partial text only in the event, never persisted.
    assert!(handle.send(Command::SendMessage("SLOW request".into())));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(
            event,
            UiEvent::TextDelta { .. } | UiEvent::TurnFailed { .. }
        )
    });
    let saw_delta = events
        .iter()
        .any(|event| matches!(event, UiEvent::TextDelta { delta, .. } if delta == "partial"));
    assert!(saw_delta, "expected partial delta before cancellation");
    let started = Instant::now();
    assert!(handle.send(Command::CancelTurn));
    let events = drain_until(&handle, Duration::from_secs(5), |event| {
        matches!(
            event,
            UiEvent::TurnCancelled { .. } | UiEvent::TurnFailed { .. }
        )
    });
    assert!(started.elapsed() < Duration::from_secs(2));
    let cancelled = events
        .iter()
        .find_map(|event| match event {
            UiEvent::TurnCancelled {
                partial, snapshot, ..
            } => Some((partial.clone(), snapshot.clone())),
            _ => None,
        })
        .expect("cancel should produce TurnCancelled");
    assert_eq!(cancelled.0, "partial");
    let stored_messages = cancelled.1.messages;
    // Previous two messages remain, this turn's user message was saved before
    // the provider call, and the cancelled assistant partial must not persist.
    assert_eq!(stored_messages.len(), 3);
    assert_eq!(stored_messages[0].content, "Hello");
    assert_eq!(stored_messages[2].content, "SLOW request");
    assert!(stored_messages
        .iter()
        .all(|message| message.content != "partial"));

    drop(handle);
    std::fs::remove_dir_all(dir).unwrap();
}
