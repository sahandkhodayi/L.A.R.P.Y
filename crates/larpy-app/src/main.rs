//! L.A.R.P.Y. native desktop entry point.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::Parser;
use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

use larpy_core::config::{load_dotenv_into, SecretString, Settings};
use larpy_core::models::StreamEvent;
use larpy_core::provider::ChatProvider;
use larpy_core::store::LarpyStore;
use larpy_platform::detect_platform_info;
use larpy_platform::secrets::{resolve_startup_api_key, KeyringSecretStore};
use larpy_provider::OpenAICompatibleProvider;
use larpy_reader::ocr::OcrEngine;
use larpy_reader::PythonPix2TextWorker;
use larpy_storage::SqliteStore;
use larpy_voice::{create_default_voice_service, VoiceService};

#[derive(Parser, Debug)]
#[command(
    name = "larpy",
    version,
    about = "L.A.R.P.Y. — native Rust desktop personal AI companion"
)]
struct Cli {
    /// Run headless diagnostics (storage, credentials, OCR, voice, platform) without opening a window.
    #[arg(long)]
    doctor: bool,
    /// Perform one real minimal completion against the configured provider/model and exit.
    #[arg(long, conflicts_with_all = ["doctor", "check_streaming"])]
    check_connection: bool,
    /// Perform one real streaming completion against the configured provider/model and exit.
    #[arg(long, conflicts_with_all = ["doctor", "check_connection"])]
    check_streaming: bool,
}

fn main() -> ExitCode {
    init_tracing();
    let cli = Cli::parse();
    let env = match load_environment() {
        Ok(env) => env,
        Err(error) => {
            eprintln!("Configuration error: {error}");
            return ExitCode::from(2);
        }
    };
    let settings = match Settings::from_env_map_allow_missing_key(&env) {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("Configuration error: {error}");
            return ExitCode::from(2);
        }
    };
    if cli.doctor {
        return run_doctor(settings, env);
    }
    if cli.check_connection {
        return run_check(false, settings, env);
    }
    if cli.check_streaming {
        return run_check(true, settings, env);
    }
    run_desktop(settings, env)
}

fn init_tracing() {
    // sctk-adwaita (Wayland client-side decorations, pulled in transitively by
    // winit) probes xdg-desktop-portal for `color-scheme` with a 100 ms
    // dbus-send timeout and logs a loud error when the portal is absent (common
    // on WSLg). L.A.R.P.Y. uses its own explicit Midnight/Dark theme, so the
    // probe is irrelevant; silence only that dependency target by default and
    // keep all other warnings/errors visible. LARPY_LOG overrides this filter.
    let filter = std::env::var("LARPY_LOG").unwrap_or_else(|_| "warn,sctk_adwaita=off".into());
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}

fn load_environment() -> Result<HashMap<String, String>, larpy_core::LarpyError> {
    let mut env: HashMap<String, String> = std::env::vars().collect();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    load_dotenv_into(&cwd.join(".env"), &mut env)?;
    Ok(env)
}

fn run_desktop(settings: Settings, env: HashMap<String, String>) -> ExitCode {
    let platform = detect_platform_info();
    if platform.platform != "windows" && platform.display_server == "none" {
        eprintln!(
            "Desktop UI unavailable: no graphical display detected (DISPLAY / WAYLAND_DISPLAY)."
        );
        eprintln!(
            "L.A.R.P.Y. is a native desktop application; it will not silently fall back to a terminal UI."
        );
        eprintln!(
            "Run inside Windows, WSLg, or a Linux desktop session. For headless diagnostics run `larpy --doctor`."
        );
        return ExitCode::from(1);
    }
    match larpy_ui::run(settings, env) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Could not start the native desktop window: {error}");
            eprintln!("A graphical display with software-rendered Iced support is required.");
            ExitCode::from(1)
        }
    }
}

fn run_doctor(settings: Settings, env: HashMap<String, String>) -> ExitCode {
    println!("L.A.R.P.Y. {} diagnostics", env!("CARGO_PKG_VERSION"));
    println!("Provider: {}", settings.provider());
    println!("Base URL: {}", settings.base_url());
    println!("Model: {}", settings.model());
    println!("Request timeout: {:.0}s", settings.request_timeout());
    println!("Database: {}", settings.db_path().display());
    println!("Data folder: {}", settings.data_dir().display());

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Could not start diagnostics runtime: {error}");
            return ExitCode::from(1);
        }
    };

    let keyring = KeyringSecretStore::new();
    let (key, source) = runtime.block_on(resolve_startup_api_key(&env, &keyring));
    match key {
        Some(_) => println!("API key: configured ({source}; value hidden)"),
        None => println!(
            "API key: not configured (set LARPY_API_KEY or add it in the desktop Settings workspace)"
        ),
    }

    let store = match SqliteStore::open(settings.db_path()) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("Storage: ERROR: {error}");
            return ExitCode::from(1);
        }
    };
    let schema = store.schema_version().unwrap_or(-1);
    let conversations = store.list_conversations(200).map(|v| v.len()).unwrap_or(0);
    let pages = store.list_extractions(200).map(|v| v.len()).unwrap_or(0);
    let preferences = store.load_preferences().unwrap_or_default();
    println!("SQLite schema: v{schema} (conversations={conversations}, reader pages={pages})");
    println!(
        "Preferences: theme={}, reduced_motion={}, voice_enabled={}, voice_consent={}, stt_language={}",
        preferences.theme,
        preferences.reduced_motion,
        preferences.voice_enabled,
        preferences.voice_consent,
        preferences.stt_language
    );

    let ocr = PythonPix2TextWorker::new();
    let ocr_status = ocr.availability();
    if ocr_status.available {
        println!(
            "Local OCR: available ({}{})",
            ocr_status.engine,
            ocr_status
                .version
                .map(|v| format!(" {v}"))
                .unwrap_or_default()
        );
    } else {
        println!(
            "Local OCR: unavailable — {}",
            ocr_status.reason.unwrap_or_else(|| "unknown reason".into())
        );
        if let Some(hint) = ocr_status.install_hint {
            println!("  hint: {hint}");
        }
    }

    let voice: VoiceService = create_default_voice_service();
    let status = voice.status();
    for (label, engine) in [
        ("Microphone", status.recorder),
        ("Speech-to-text", status.recognition),
        ("Text-to-speech", status.synthesis),
    ] {
        if engine.available {
            println!(
                "{label}: available ({}{})",
                engine.engine.unwrap_or_default(),
                engine
                    .model
                    .map(|m| format!(" · model {m}"))
                    .unwrap_or_default()
            );
        } else {
            println!(
                "{label}: unavailable — {}",
                engine.reason.unwrap_or_else(|| "unknown reason".into())
            );
            if let Some(hint) = engine.install_hint {
                if !hint.is_empty() {
                    println!("  hint: {hint}");
                }
            }
        }
    }

    let platform = detect_platform_info();
    println!(
        "Platform: {} · {} · display {} · WSL={} · WSLg={}",
        platform.platform,
        platform.environment_label,
        platform.display_server,
        platform.is_wsl,
        platform.wslg
    );
    for note in platform.notes {
        println!("  note: {note}");
    }
    let capture = larpy_platform::screen_capture_info();
    if capture.supported {
        println!("Screen capture: available ({})", capture.methods.join(", "));
    } else {
        println!("Screen capture: unavailable (image import still works)");
    }
    if let Some(note) = capture.notes.first() {
        println!("  note: {note}");
    }
    println!("Desktop UI: native Iced (CPU software renderer, no WebView/GPU required)");
    ExitCode::SUCCESS
}

fn run_check(streaming: bool, settings: Settings, env: HashMap<String, String>) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Could not start runtime: {error}");
            return ExitCode::from(1);
        }
    };
    let keyring = KeyringSecretStore::new();
    let (key, _source) = runtime.block_on(resolve_startup_api_key(&env, &keyring));
    let Some(key) = key else {
        eprintln!(
            "No API key configured. Set LARPY_API_KEY, use .env, or save a key in the desktop Settings workspace."
        );
        return ExitCode::from(2);
    };
    let provider = match OpenAICompatibleProvider::from_parts(
        settings.base_url(),
        key,
        settings.request_timeout_duration(),
    ) {
        Ok(provider) => provider,
        Err(error) => {
            eprintln!("Configuration error: {error}");
            return ExitCode::from(2);
        }
    };
    if streaming {
        runtime.block_on(run_streaming_check(provider, settings.model()))
    } else {
        runtime.block_on(run_connection_check(provider, settings.model()))
    }
}

async fn run_connection_check(provider: OpenAICompatibleProvider, model: &str) -> ExitCode {
    match provider.test_connection(model).await {
        Ok(result) => {
            println!(
                "Connection verified: model={} · {} ms · reply={:?}",
                result.model, result.latency_ms, result.reply
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Connection failed: {error}");
            ExitCode::from(1)
        }
    }
}

async fn run_streaming_check(provider: OpenAICompatibleProvider, model: &str) -> ExitCode {
    let request = larpy_core::provider::ChatRequest {
        model: model.to_string(),
        messages: vec![larpy_core::models::ChatMessage::new(
            larpy_core::models::Role::User,
            "Reply with one short sentence confirming streaming works: L.A.R.P.Y. streaming online.",
        )],
    };
    let started = Instant::now();
    let mut stream = provider.stream_chat(request, CancellationToken::new());
    let mut text = String::new();
    let mut finish_reason = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(StreamEvent::TextDelta { text: delta }) => text.push_str(&delta),
            Ok(StreamEvent::StreamComplete {
                finish_reason: reason,
            }) => {
                finish_reason = reason;
            }
            Err(error) => {
                eprintln!("Streaming failed: {error}");
                return ExitCode::from(1);
            }
        }
    }
    if text.trim().is_empty() {
        eprintln!("Streaming failed: provider returned no text.");
        return ExitCode::from(1);
    }
    let elapsed = started.elapsed();
    println!(
        "Streaming verified: {} chars in {} ms · finish={} · reply={:?}",
        text.chars().count(),
        elapsed.as_millis(),
        finish_reason.as_deref().unwrap_or("unknown"),
        text.trim()
    );
    let _ = SecretString::new("");
    let _ = Duration::from_secs(1);
    ExitCode::SUCCESS
}

// Keep the helper imports used across platform variants.
#[allow(dead_code)]
fn _anchors(_: &dyn LarpyStore, _: &dyn OcrEngine) {}
