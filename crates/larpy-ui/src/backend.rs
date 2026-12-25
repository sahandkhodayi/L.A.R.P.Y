//! Background runtime that owns the async core, SQLite store, Reader and voice
//! services. The UI communicates with it through typed commands and events.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use tokio::sync::mpsc as tokio_mpsc;
use tokio_util::sync::CancellationToken;

use larpy_core::config::{
    validate_api_key, validate_base_url, validate_model_id, SecretString, Settings,
};
use larpy_core::events::TranscriptResult;
use larpy_core::models::{
    ConnectionTestResult, Conversation, ConversationSummary, ExtractionRecord, MessageSource,
    ProviderCapabilities, ReaderMode, Role, StoredMessage, TurnFailure,
};
use larpy_core::preferences::AppPreferences;
use larpy_core::provider::{ChatProvider, UnconfiguredProvider};
use larpy_core::secrets::SecretStore;
use larpy_core::state::AssistantState;
use larpy_core::store::LarpyStore;
use larpy_core::{ConversationService, LarpyError};
use larpy_platform::secrets::{resolve_startup_api_key, KeyringSecretStore};
use larpy_platform::PlatformInfo;
use larpy_provider::OpenAICompatibleProvider;
use larpy_reader::ocr::{OcrAvailability, PythonPix2TextWorker};
use larpy_reader::{Captures, ReaderCapabilities, ReaderService};
use larpy_storage::SqliteStore;
use larpy_voice::{create_default_voice_service, VoiceService, VoiceStatus};

const HISTORY_LIMIT: usize = 200;

#[derive(Debug)]
pub enum Command {
    SendMessage(String),
    CancelTurn,
    StopSpeaking,
    NewConversation,
    LoadConversation(i64),
    RenameConversation {
        id: i64,
        title: String,
    },
    DeleteConversation(i64),
    SearchConversations(String),
    UpdateProvider {
        base_url: String,
        model: String,
    },
    TestConnection {
        base_url: String,
        model: String,
    },
    ListModels {
        base_url: String,
        model: String,
    },
    SaveApiKey {
        key: SecretString,
    },
    SavePreferences(AppPreferences),
    CaptureRegion,
    ImportImage(String),
    RunOcr(i64),
    SaveExtraction {
        id: i64,
        markdown: String,
    },
    GetExtraction(i64),
    DeleteExtraction(i64),
    SendExtraction {
        id: i64,
        mode: ReaderMode,
        question: Option<String>,
        markdown: Option<String>,
    },
    BeginListening,
    EndListening,
    CancelListening,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosticsError {
    pub category: String,
    pub message: String,
    pub retry_after: Option<f64>,
}

impl DiagnosticsError {
    pub fn from_error(error: &LarpyError) -> Self {
        Self {
            category: error.category().to_string(),
            message: error.to_string(),
            retry_after: error.retry_after(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SettingsView {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub request_timeout: f64,
    pub db_path: String,
    pub data_dir: String,
    pub captures_dir: String,
    pub system_prompt_enabled: bool,
    pub hotkey: String,
    pub app_version: String,
    pub credentials_configured: bool,
    pub credential_source: String,
}

#[derive(Debug, Clone)]
pub struct ConversationSnapshot {
    pub conversations: Vec<ConversationSummary>,
    pub active_conversation: Option<Conversation>,
    pub messages: Vec<StoredMessage>,
    pub model: String,
    pub capabilities: ProviderCapabilities,
    pub streaming: bool,
}

#[derive(Debug, Clone)]
pub struct ReaderSummary {
    pub id: i64,
    pub source_label: String,
    pub source_kind: String,
    pub status: String,
    pub preview: String,
    pub warning_count: usize,
    pub has_image: bool,
    pub updated_at: String,
}

impl ReaderSummary {
    pub fn from_record(record: &ExtractionRecord) -> Self {
        Self {
            id: record.id,
            source_label: record.source_label.clone(),
            source_kind: record.source_kind.clone(),
            status: record.status.clone(),
            preview: record.preview_line(),
            warning_count: record.warning_count(),
            has_image: record.image_path.is_some(),
            updated_at: record
                .updated_at
                .with_timezone(&Local)
                .format("%b %d · %H:%M")
                .to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReaderCapabilityInfo {
    pub capture_supported: bool,
    pub capture_methods: Vec<String>,
    pub capture_notes: Vec<String>,
    pub ocr: OcrAvailability,
}

impl From<ReaderCapabilities> for ReaderCapabilityInfo {
    fn from(capabilities: ReaderCapabilities) -> Self {
        Self {
            capture_supported: capabilities.capture_supported,
            capture_methods: capabilities.capture_methods,
            capture_notes: capabilities.capture_notes,
            ocr: capabilities.ocr,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReaderSnapshot {
    pub capabilities: ReaderCapabilityInfo,
    pub summaries: Vec<ReaderSummary>,
}

#[derive(Debug, Clone)]
pub struct ReaderDocumentPayload {
    pub record: ExtractionRecord,
    pub preview_png: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct Bootstrap {
    pub settings: SettingsView,
    pub preferences: AppPreferences,
    pub conversations: Vec<ConversationSummary>,
    pub active_conversation: Option<Conversation>,
    pub messages: Vec<StoredMessage>,
    pub model: String,
    pub capabilities: ProviderCapabilities,
    pub reader: ReaderSnapshot,
    pub voice: VoiceStatus,
    pub platform: PlatformInfo,
    pub startup_error: Option<String>,
    pub assistant_state: AssistantState,
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum UiEvent {
    Bootstrapped(Box<Bootstrap>),
    Fatal(String),
    ConversationSnapshot(ConversationSnapshot),
    ConversationList(Vec<ConversationSummary>),
    TurnStarted {
        turn_id: u64,
        user_text: String,
        source: Option<MessageSource>,
    },
    TextDelta {
        turn_id: u64,
        delta: String,
    },
    TurnComplete {
        turn_id: u64,
        snapshot: ConversationSnapshot,
    },
    TurnCancelled {
        turn_id: u64,
        partial: String,
        snapshot: ConversationSnapshot,
    },
    TurnFailed {
        turn_id: u64,
        message: String,
        partial: String,
        offline: bool,
        snapshot: ConversationSnapshot,
    },
    StateChanged(AssistantState),
    ConnectionTestFinished(Result<ConnectionTestResult, DiagnosticsError>),
    ModelsDiscovered {
        models: Vec<String>,
        model: String,
        error: Option<DiagnosticsError>,
    },
    ProviderUpdated {
        base_url: String,
        model: String,
        credentials_configured: bool,
        credential_source: String,
    },
    CredentialsUpdated {
        configured: bool,
        source: String,
        warning: Option<String>,
    },
    PreferencesSaved(AppPreferences),
    ReaderUpdated(ReaderSnapshot),
    ReaderDocument(Box<ReaderDocumentPayload>),
    ReaderDocumentDeleted(i64),
    CaptureCancelled,
    ReaderBusy(bool, String),
    ReaderError(String),
    VoiceListeningStarted,
    VoiceListeningStopped,
    VoiceTranscript {
        text: String,
        auto_sent: bool,
        result: TranscriptResult,
    },
    VoiceError(String),
    ErrorBanner(String),
    Notice(String),
}

pub struct BackendHandle {
    commands: tokio_mpsc::UnboundedSender<Command>,
    events: std::sync::mpsc::Receiver<UiEvent>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl BackendHandle {
    pub fn spawn(settings: Settings, env: HashMap<String, String>) -> Self {
        let (command_tx, command_rx) = tokio_mpsc::unbounded_channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let event_for_error = event_tx.clone();
        match std::thread::Builder::new()
            .name("larpy-backend".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build();
                match runtime {
                    Ok(runtime) => {
                        runtime.block_on(run_backend(settings, env, command_rx, event_tx));
                    }
                    Err(error) => {
                        let _ = event_tx.send(UiEvent::Fatal(format!(
                            "Could not start the async backend runtime: {error}"
                        )));
                    }
                }
            }) {
            Ok(join) => Self {
                commands: command_tx,
                events: event_rx,
                join: Some(join),
            },
            Err(error) => {
                let _ = event_for_error.send(UiEvent::Fatal(format!(
                    "Could not start the background worker thread: {error}"
                )));
                Self {
                    commands: command_tx,
                    events: event_rx,
                    join: None,
                }
            }
        }
    }

    pub fn send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }

    pub fn drain_events(&self) -> Vec<UiEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for BackendHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct RuntimeConfig {
    base_url: String,
    model: String,
    timeout: Duration,
}

struct SecretState {
    key: Option<SecretString>,
    source: String,
}

struct StateController {
    current: Mutex<AssistantState>,
    events: std::sync::mpsc::Sender<UiEvent>,
}

impl StateController {
    fn new(initial: AssistantState, events: std::sync::mpsc::Sender<UiEvent>) -> Self {
        Self {
            current: Mutex::new(initial),
            events,
        }
    }

    fn current(&self) -> AssistantState {
        self.current
            .lock()
            .map(|guard| *guard)
            .unwrap_or(AssistantState::Idle)
    }

    fn set(&self, next: AssistantState) {
        let Ok(mut guard) = self.current.lock() else {
            return;
        };
        if *guard != next {
            *guard = next;
            let _ = self.events.send(UiEvent::StateChanged(next));
        }
    }

    fn set_if(&self, expected: AssistantState, next: AssistantState) {
        let Ok(mut guard) = self.current.lock() else {
            return;
        };
        if *guard == expected {
            *guard = next;
            let _ = self.events.send(UiEvent::StateChanged(next));
        }
    }
}

#[derive(Clone)]
struct Shared {
    store: Arc<dyn LarpyStore>,
    service: Arc<tokio::sync::Mutex<ConversationService>>,
    reader: Arc<ReaderService>,
    reader_caps: Arc<ReaderCapabilityInfo>,
    voice: Arc<VoiceService>,
    events: std::sync::mpsc::Sender<UiEvent>,
    state: Arc<StateController>,
    streaming: Arc<AtomicBool>,
    active_cancel: Arc<tokio::sync::Mutex<Option<(u64, CancellationToken)>>>,
    turn_counter: Arc<AtomicU64>,
    speak_generation: Arc<AtomicU64>,
    reader_busy: Arc<AtomicBool>,
}

impl Shared {
    fn emit(&self, event: UiEvent) {
        let _ = self.events.send(event);
    }

    fn reader_snapshot(&self) -> ReaderSnapshot {
        let summaries = self
            .reader
            .list(50)
            .unwrap_or_default()
            .iter()
            .map(ReaderSummary::from_record)
            .collect();
        ReaderSnapshot {
            capabilities: (*self.reader_caps).clone(),
            summaries,
        }
    }

    fn reader_updated(&self) {
        self.emit(UiEvent::ReaderUpdated(self.reader_snapshot()));
    }

    fn document_payload(&self, record: ExtractionRecord) -> ReaderDocumentPayload {
        let preview_png = self
            .reader
            .preview_for_record(&record)
            .ok()
            .flatten()
            .map(|preview| preview.png_bytes);
        ReaderDocumentPayload {
            record,
            preview_png,
        }
    }

    fn finish_work(&self) {
        self.state
            .set_if(AssistantState::Working, AssistantState::Idle);
    }

    fn set_busy_state(&self) {
        if matches!(
            self.state.current(),
            AssistantState::Idle | AssistantState::Error | AssistantState::Offline
        ) {
            self.state.set(AssistantState::Working);
        }
    }

    async fn conversation_snapshot(&self) -> ConversationSnapshot {
        let service = self.service.lock().await;
        snapshot_from_service(&service)
    }

    async fn spawn_turn(&self, text: String, source: Option<MessageSource>) -> bool {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            self.emit(UiEvent::ErrorBanner("Message cannot be empty.".into()));
            return false;
        }
        if self.streaming.swap(true, Ordering::SeqCst) {
            self.emit(UiEvent::ErrorBanner(
                "A reply is already being generated.".into(),
            ));
            return false;
        }
        let turn_id = self.turn_counter.fetch_add(1, Ordering::SeqCst) + 1;
        let cancel = CancellationToken::new();
        {
            let mut active = self.active_cancel.lock().await;
            *active = Some((turn_id, cancel.clone()));
        }
        self.state.set(AssistantState::Thinking);
        self.emit(UiEvent::TurnStarted {
            turn_id,
            user_text: trimmed.clone(),
            source: source.clone(),
        });
        let shared = self.clone();
        tokio::spawn(async move {
            let mut service = shared.service.lock().await;
            let events = shared.events.clone();
            let result = service
                .stream_reply(&trimmed, source, cancel, move |delta| {
                    let _ = events.send(UiEvent::TextDelta {
                        turn_id,
                        delta: delta.to_string(),
                    });
                })
                .await;
            let snapshot = snapshot_from_service(&service);
            drop(service);
            shared.streaming.store(false, Ordering::SeqCst);
            {
                let mut active = shared.active_cancel.lock().await;
                if active.as_ref().map(|(id, _)| *id) == Some(turn_id) {
                    *active = None;
                }
            }
            shared.reader_updated();
            match result {
                Ok(stored) => {
                    shared.emit(UiEvent::TurnComplete { turn_id, snapshot });
                    shared.state.set(AssistantState::Idle);
                    if shared.voice.should_auto_speak() && !stored.content.trim().is_empty() {
                        shared.spawn_speaking(stored.content);
                    }
                }
                Err(TurnFailure::Cancelled { partial }) => {
                    shared.emit(UiEvent::TurnCancelled {
                        turn_id,
                        partial,
                        snapshot,
                    });
                    shared.state.set(AssistantState::Idle);
                }
                Err(TurnFailure::Failed { error, partial, .. }) => {
                    let offline = error.is_offline();
                    let message = error.to_string();
                    shared.emit(UiEvent::TurnFailed {
                        turn_id,
                        message,
                        partial,
                        offline,
                        snapshot,
                    });
                    shared.state.set(if offline {
                        AssistantState::Offline
                    } else {
                        AssistantState::Error
                    });
                }
            }
        });
        true
    }

    fn spawn_speaking(&self, text: String) {
        if !self.voice.should_auto_speak() {
            return;
        }
        let synthesis = self.voice.status().synthesis;
        if !synthesis.available {
            if let Some(reason) = synthesis.reason {
                self.emit(UiEvent::VoiceError(reason));
            }
            return;
        }
        let generation = self.speak_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.state.set(AssistantState::Speaking);
        let shared = self.clone();
        tokio::spawn(async move {
            let result = shared.voice.speak_reply(&text).await;
            if shared.speak_generation.load(Ordering::SeqCst) != generation {
                return;
            }
            if let Err(error) = result {
                if !matches!(error, LarpyError::Cancelled) {
                    shared.emit(UiEvent::VoiceError(error.to_string()));
                }
            }
            shared
                .state
                .set_if(AssistantState::Speaking, AssistantState::Idle);
        });
    }
}

fn snapshot_from_service(service: &ConversationService) -> ConversationSnapshot {
    ConversationSnapshot {
        conversations: service.history(HISTORY_LIMIT).unwrap_or_default(),
        active_conversation: service.conversation().cloned(),
        messages: service.message_records(),
        model: service.model().to_string(),
        capabilities: service.capabilities(),
        streaming: service.is_streaming(),
    }
}

async fn run_backend(
    settings: Settings,
    env: HashMap<String, String>,
    mut commands: tokio_mpsc::UnboundedReceiver<Command>,
    events: std::sync::mpsc::Sender<UiEvent>,
) {
    let emit = |event: UiEvent| {
        let _ = events.send(event);
    };
    let sqlite = match SqliteStore::open(settings.db_path()) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            emit(UiEvent::Fatal(error.to_string()));
            return;
        }
    };
    let legacy_prefs_path = settings.data_dir().join("desktop.json");
    let _ = sqlite.import_legacy_desktop_json(&legacy_prefs_path);
    let store: Arc<dyn LarpyStore> = sqlite.clone();
    let preferences = store.load_preferences().unwrap_or_default();

    let mut base_url = settings.base_url().to_string();
    if !env.contains_key("LARPY_BASE_URL") {
        if let Some(raw) = preferences.base_url_override.as_deref() {
            if let Ok(validated) = validate_base_url(raw) {
                base_url = validated;
            }
        }
    }
    let mut model = settings.model().to_string();
    if !env.contains_key("LARPY_MODEL") {
        if let Some(raw) = preferences.model_override.as_deref() {
            if let Ok(validated) = validate_model_id(raw) {
                model = validated;
            }
        }
    }
    let timeout = settings.request_timeout_duration();

    let keyring = Arc::new(KeyringSecretStore::new());
    let (secret_key, credential_source) = resolve_startup_api_key(&env, keyring.as_ref()).await;

    let provider_result = build_provider(secret_key.as_ref(), &base_url, timeout);
    let provider: Arc<dyn ChatProvider> = match provider_result {
        Ok(provider) => provider,
        Err(error) => {
            emit(UiEvent::ErrorBanner(error.to_string()));
            Arc::new(UnconfiguredProvider)
        }
    };
    let service = match ConversationService::new(
        Arc::clone(&store),
        provider,
        &model,
        settings.system_prompt(),
    ) {
        Ok(service) => Arc::new(tokio::sync::Mutex::new(service)),
        Err(error) => {
            emit(UiEvent::Fatal(error.to_string()));
            return;
        }
    };
    let mut startup_error = None;
    {
        let mut guard = service.lock().await;
        if let Err(error) = guard.resume_latest() {
            startup_error = Some(error.to_string());
        }
    }

    let captures_dir = settings.data_dir().join("captures");
    let captures = match Captures::new(&captures_dir) {
        Ok(captures) => captures,
        Err(error) => {
            emit(UiEvent::Fatal(error.to_string()));
            return;
        }
    };
    let ocr = Arc::new(PythonPix2TextWorker::new());
    let reader = Arc::new(ReaderService::new(Arc::clone(&store), captures, ocr, 0.6));
    let reader_caps = Arc::new(ReaderCapabilityInfo::from(reader.capabilities()));

    let voice = Arc::new(create_default_voice_service());
    voice.configure_from_preferences(&preferences);
    let platform = larpy_platform::detect_platform_info();

    let initial_state = if secret_key.is_none() {
        AssistantState::Offline
    } else {
        AssistantState::Idle
    };
    let state = Arc::new(StateController::new(initial_state, events.clone()));
    let shared = Shared {
        store: Arc::clone(&store),
        service: Arc::clone(&service),
        reader: Arc::clone(&reader),
        reader_caps,
        voice: Arc::clone(&voice),
        events: events.clone(),
        state,
        streaming: Arc::new(AtomicBool::new(false)),
        active_cancel: Arc::new(tokio::sync::Mutex::new(None)),
        turn_counter: Arc::new(AtomicU64::new(0)),
        speak_generation: Arc::new(AtomicU64::new(0)),
        reader_busy: Arc::new(AtomicBool::new(false)),
    };
    let mut runtime = RuntimeConfig {
        base_url: base_url.clone(),
        model: model.clone(),
        timeout,
    };
    let mut secret = SecretState {
        key: secret_key,
        source: credential_source,
    };

    let snapshot = shared.conversation_snapshot().await;
    let settings_view = SettingsView {
        provider: settings.provider().to_string(),
        base_url: runtime.base_url.clone(),
        model: runtime.model.clone(),
        request_timeout: settings.request_timeout(),
        db_path: settings.db_path().display().to_string(),
        data_dir: settings.data_dir().display().to_string(),
        captures_dir: captures_dir.display().to_string(),
        system_prompt_enabled: !settings.system_prompt().is_empty(),
        hotkey: settings.hotkey().to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        credentials_configured: secret.key.is_some(),
        credential_source: secret.source.clone(),
    };
    shared.emit(UiEvent::Bootstrapped(Box::new(Bootstrap {
        settings: settings_view,
        preferences: preferences.clone(),
        conversations: snapshot.conversations,
        active_conversation: snapshot.active_conversation,
        messages: snapshot.messages,
        model: snapshot.model,
        capabilities: snapshot.capabilities,
        reader: shared.reader_snapshot(),
        voice: voice.status(),
        platform,
        startup_error,
        assistant_state: shared.state.current(),
    })));

    while let Some(command) = commands.recv().await {
        match command {
            Command::SendMessage(text) => {
                shared.spawn_turn(text, None).await;
            }
            Command::CancelTurn => {
                let active = shared.active_cancel.lock().await.clone();
                if let Some((_id, token)) = active {
                    token.cancel();
                }
            }
            Command::StopSpeaking => {
                shared.speak_generation.fetch_add(1, Ordering::SeqCst);
                let _ = shared.voice.stop_speaking().await;
                shared
                    .state
                    .set_if(AssistantState::Speaking, AssistantState::Idle);
            }
            Command::NewConversation => {
                if shared.streaming.load(Ordering::SeqCst) {
                    shared.emit(UiEvent::ErrorBanner(
                        "Cannot start a new conversation while a reply is being generated.".into(),
                    ));
                    continue;
                }
                let result = {
                    let mut service = service.lock().await;
                    service.start_new().map(|_| snapshot_from_service(&service))
                };
                match result {
                    Ok(snapshot) => shared.emit(UiEvent::ConversationSnapshot(snapshot)),
                    Err(error) => shared.emit(UiEvent::ErrorBanner(error.to_string())),
                }
            }
            Command::LoadConversation(id) => {
                if shared.streaming.load(Ordering::SeqCst) {
                    shared.emit(UiEvent::ErrorBanner(
                        "Cannot switch conversations while a reply is being generated.".into(),
                    ));
                    continue;
                }
                let result = {
                    let mut service = service.lock().await;
                    service
                        .load_conversation(id)
                        .map(|_| snapshot_from_service(&service))
                };
                match result {
                    Ok(snapshot) => shared.emit(UiEvent::ConversationSnapshot(snapshot)),
                    Err(error) => shared.emit(UiEvent::ErrorBanner(error.to_string())),
                }
            }
            Command::RenameConversation { id, title } => {
                if shared.streaming.load(Ordering::SeqCst) {
                    shared.emit(UiEvent::ErrorBanner(
                        "Cannot rename conversations while a reply is being generated.".into(),
                    ));
                    continue;
                }
                let result = {
                    let mut service = service.lock().await;
                    service
                        .rename_conversation(id, &title)
                        .map(|_| snapshot_from_service(&service))
                };
                match result {
                    Ok(snapshot) => shared.emit(UiEvent::ConversationSnapshot(snapshot)),
                    Err(error) => shared.emit(UiEvent::ErrorBanner(error.to_string())),
                }
            }
            Command::DeleteConversation(id) => {
                if shared.streaming.load(Ordering::SeqCst) {
                    shared.emit(UiEvent::ErrorBanner(
                        "Cannot delete conversations while a reply is being generated.".into(),
                    ));
                    continue;
                }
                let result = {
                    let mut service = service.lock().await;
                    service
                        .delete_conversation(id)
                        .map(|_| snapshot_from_service(&service))
                };
                match result {
                    Ok(snapshot) => {
                        shared.emit(UiEvent::ConversationSnapshot(snapshot));
                        shared.reader_updated();
                    }
                    Err(error) => shared.emit(UiEvent::ErrorBanner(error.to_string())),
                }
            }
            Command::SearchConversations(query) => {
                let results = if query.trim().is_empty() {
                    store.list_conversations(HISTORY_LIMIT).unwrap_or_default()
                } else {
                    store.search_conversations(&query, 100).unwrap_or_default()
                };
                shared.emit(UiEvent::ConversationList(results));
            }
            Command::UpdateProvider { base_url, model } => {
                match apply_provider_config(&shared, &mut runtime, &mut secret, &base_url, &model)
                    .await
                {
                    Ok(()) => shared.emit(UiEvent::ProviderUpdated {
                        base_url: runtime.base_url.clone(),
                        model: runtime.model.clone(),
                        credentials_configured: secret.key.is_some(),
                        credential_source: secret.source.clone(),
                    }),
                    Err(error) => shared.emit(UiEvent::ErrorBanner(error.to_string())),
                }
            }
            Command::TestConnection { base_url, model } => {
                match apply_provider_config(&shared, &mut runtime, &mut secret, &base_url, &model)
                    .await
                {
                    Err(error) => {
                        let diagnostics = DiagnosticsError::from_error(&error);
                        shared.emit(UiEvent::ConnectionTestFinished(Err(diagnostics)));
                    }
                    Ok(()) => {
                        shared.emit(UiEvent::ProviderUpdated {
                            base_url: runtime.base_url.clone(),
                            model: runtime.model.clone(),
                            credentials_configured: secret.key.is_some(),
                            credential_source: secret.source.clone(),
                        });
                        let shared = shared.clone();
                        shared.set_busy_state();
                        tokio::spawn(async move {
                            let result = {
                                let service = shared.service.lock().await;
                                service.test_connection().await
                            };
                            match result {
                                Ok(result) => {
                                    shared.emit(UiEvent::ConnectionTestFinished(Ok(result)));
                                    shared.finish_work();
                                }
                                Err(error) => {
                                    let offline = error.is_offline();
                                    let diagnostics = DiagnosticsError::from_error(&error);
                                    shared.emit(UiEvent::ConnectionTestFinished(Err(diagnostics)));
                                    if matches!(
                                        shared.state.current(),
                                        AssistantState::Working | AssistantState::Idle
                                    ) {
                                        shared.state.set(if offline {
                                            AssistantState::Offline
                                        } else {
                                            AssistantState::Error
                                        });
                                    }
                                }
                            }
                        });
                    }
                }
            }
            Command::ListModels { base_url, model } => {
                match apply_provider_config(&shared, &mut runtime, &mut secret, &base_url, &model)
                    .await
                {
                    Err(error) => {
                        let diagnostics = DiagnosticsError::from_error(&error);
                        shared.emit(UiEvent::ModelsDiscovered {
                            models: Vec::new(),
                            model: runtime.model.clone(),
                            error: Some(diagnostics),
                        });
                    }
                    Ok(()) => {
                        shared.emit(UiEvent::ProviderUpdated {
                            base_url: runtime.base_url.clone(),
                            model: runtime.model.clone(),
                            credentials_configured: secret.key.is_some(),
                            credential_source: secret.source.clone(),
                        });
                        let shared = shared.clone();
                        shared.set_busy_state();
                        tokio::spawn(async move {
                            let result = {
                                let service = shared.service.lock().await;
                                service.list_models().await
                            };
                            match result {
                                Ok(models) => {
                                    shared.emit(UiEvent::ModelsDiscovered {
                                        models,
                                        model: shared.service.lock().await.model().to_string(),
                                        error: None,
                                    });
                                    shared.finish_work();
                                }
                                Err(error) => {
                                    let offline = error.is_offline();
                                    let diagnostics = DiagnosticsError::from_error(&error);
                                    shared.emit(UiEvent::ModelsDiscovered {
                                        models: Vec::new(),
                                        model: runtime_model(&shared).await,
                                        error: Some(diagnostics),
                                    });
                                    if matches!(
                                        shared.state.current(),
                                        AssistantState::Working | AssistantState::Idle
                                    ) {
                                        shared.state.set(if offline {
                                            AssistantState::Offline
                                        } else {
                                            AssistantState::Error
                                        });
                                    }
                                }
                            }
                        });
                    }
                }
            }
            Command::SaveApiKey { key } => {
                let validated = match validate_api_key(key.expose_secret()) {
                    Ok(validated) => SecretString::new(validated),
                    Err(error) => {
                        shared.emit(UiEvent::ErrorBanner(error.to_string()));
                        continue;
                    }
                };
                let (source, warning) = match keyring.set_api_key(&validated).await {
                    Ok(()) => (keyring.backend_name().to_string(), None),
                    Err(error) => (
                        "session only".to_string(),
                        Some(format!(
                            "The key is active for this session, but it could not be saved to the OS credential store: {error}"
                        )),
                    ),
                };
                let provider =
                    match build_provider(Some(&validated), &runtime.base_url, runtime.timeout) {
                        Ok(provider) => provider,
                        Err(error) => {
                            shared.emit(UiEvent::ErrorBanner(error.to_string()));
                            continue;
                        }
                    };
                {
                    let mut service = service.lock().await;
                    service.set_provider(provider);
                }
                secret.key = Some(validated);
                secret.source = source.clone();
                shared.emit(UiEvent::CredentialsUpdated {
                    configured: true,
                    source,
                    warning,
                });
                shared
                    .state
                    .set_if(AssistantState::Offline, AssistantState::Idle);
            }
            Command::SavePreferences(preferences) => {
                let mut validated = preferences.validated();
                let stored = store.load_preferences().unwrap_or_default();
                validated.base_url_override = stored.base_url_override;
                validated.model_override = stored.model_override;
                match store.save_preferences(&validated) {
                    Ok(()) => {
                        voice.configure_from_preferences(&validated);
                        shared.emit(UiEvent::PreferencesSaved(validated));
                    }
                    Err(error) => shared.emit(UiEvent::ErrorBanner(error.to_string())),
                }
            }
            Command::CaptureRegion => {
                if shared.reader_busy.swap(true, Ordering::SeqCst) {
                    shared.emit(UiEvent::ReaderError(
                        "Reader is already busy with another operation.".into(),
                    ));
                    continue;
                }
                shared.set_busy_state();
                shared.emit(UiEvent::ReaderBusy(
                    true,
                    "Select a screen region (Esc to cancel)…".into(),
                ));
                let shared = shared.clone();
                tokio::spawn(async move {
                    let reader = Arc::clone(&shared.reader);
                    let result = tokio::task::spawn_blocking(move || reader.capture_region()).await;
                    match result {
                        Ok(Ok(Some(record))) => {
                            let document_id = record.id;
                            let payload = shared.document_payload(record);
                            shared.emit(UiEvent::ReaderDocument(Box::new(payload)));
                            shared.reader_updated();

                            if shared.reader_caps.ocr.available {
                                shared.emit(UiEvent::ReaderBusy(
                                    true,
                                    "Extracting text & math with local OCR…".into(),
                                ));
                                match shared.reader.run_ocr(document_id).await {
                                    Ok(updated) => {
                                        let payload = shared.document_payload(updated);
                                        shared.emit(UiEvent::ReaderDocument(Box::new(payload)));
                                        shared.reader_updated();
                                    }
                                    Err(error) => {
                                        shared.emit(UiEvent::ReaderError(format!(
                                            "Local OCR could not extract this crop: {error}. You can type or paste the text manually."
                                        )));
                                        shared.reader_updated();
                                    }
                                }
                            } else {
                                shared.emit(UiEvent::Notice(format!(
                                    "Local OCR is unavailable ({}). The captured crop opened in Reader — type or paste the text manually.",
                                    shared
                                        .reader_caps
                                        .ocr
                                        .reason
                                        .clone()
                                        .unwrap_or_else(|| "no local OCR engine installed".into())
                                )));
                            }
                            shared.reader_busy.store(false, Ordering::SeqCst);
                            shared.emit(UiEvent::ReaderBusy(false, String::new()));
                            shared.finish_work();
                        }
                        Ok(Ok(None)) => {
                            shared.reader_busy.store(false, Ordering::SeqCst);
                            shared.emit(UiEvent::ReaderBusy(false, String::new()));
                            shared.emit(UiEvent::CaptureCancelled);
                            shared.finish_work();
                        }
                        Ok(Err(error)) => {
                            shared.reader_busy.store(false, Ordering::SeqCst);
                            shared.emit(UiEvent::ReaderBusy(false, String::new()));
                            shared.emit(UiEvent::ReaderError(error.to_string()));
                            shared.state.set(AssistantState::Error);
                        }
                        Err(error) => {
                            shared.reader_busy.store(false, Ordering::SeqCst);
                            shared.emit(UiEvent::ReaderBusy(false, String::new()));
                            shared.emit(UiEvent::ReaderError(format!(
                                "Screen capture task failed: {error}"
                            )));
                            shared.state.set(AssistantState::Error);
                        }
                    }
                });
            }
            Command::ImportImage(path) => {
                let trimmed = path.trim().to_string();
                if trimmed.is_empty() || trimmed.len() > 4096 {
                    shared.emit(UiEvent::ReaderError("Image path is not valid.".into()));
                    continue;
                }
                if shared.reader_busy.swap(true, Ordering::SeqCst) {
                    shared.emit(UiEvent::ReaderError(
                        "Reader is already busy with another operation.".into(),
                    ));
                    continue;
                }
                shared.set_busy_state();
                shared.emit(UiEvent::ReaderBusy(true, "Importing image…".into()));
                let shared = shared.clone();
                tokio::spawn(async move {
                    let reader = Arc::clone(&shared.reader);
                    let result = tokio::task::spawn_blocking(move || {
                        reader.import_file(std::path::Path::new(&trimmed))
                    })
                    .await;
                    shared.reader_busy.store(false, Ordering::SeqCst);
                    shared.emit(UiEvent::ReaderBusy(false, String::new()));
                    match result {
                        Ok(Ok(record)) => {
                            let payload = shared.document_payload(record);
                            shared.emit(UiEvent::ReaderDocument(Box::new(payload)));
                            shared.reader_updated();
                            shared.finish_work();
                        }
                        Ok(Err(error)) => {
                            shared.emit(UiEvent::ReaderError(error.to_string()));
                            shared.state.set(AssistantState::Error);
                        }
                        Err(error) => {
                            shared.emit(UiEvent::ReaderError(format!(
                                "Image import task failed: {error}"
                            )));
                            shared.state.set(AssistantState::Error);
                        }
                    }
                });
            }
            Command::RunOcr(id) => {
                if shared.reader_busy.swap(true, Ordering::SeqCst) {
                    shared.emit(UiEvent::ReaderError(
                        "Reader is already busy with another operation.".into(),
                    ));
                    continue;
                }
                shared.set_busy_state();
                shared.emit(UiEvent::ReaderBusy(
                    true,
                    "Extracting text & math with local OCR…".into(),
                ));
                let shared = shared.clone();
                tokio::spawn(async move {
                    let result = shared.reader.run_ocr(id).await;
                    shared.reader_busy.store(false, Ordering::SeqCst);
                    shared.emit(UiEvent::ReaderBusy(false, String::new()));
                    match result {
                        Ok(record) => {
                            let payload = shared.document_payload(record);
                            shared.emit(UiEvent::ReaderDocument(Box::new(payload)));
                            shared.reader_updated();
                            shared.finish_work();
                        }
                        Err(error) => {
                            shared.emit(UiEvent::ReaderError(error.to_string()));
                            shared.reader_updated();
                            shared.state.set(AssistantState::Error);
                        }
                    }
                });
            }
            Command::SaveExtraction { id, markdown } => {
                let shared_for_task = shared.clone();
                tokio::spawn(async move {
                    let reader = Arc::clone(&shared_for_task.reader);
                    let result =
                        tokio::task::spawn_blocking(move || reader.save_page(id, Some(&markdown)))
                            .await;
                    match result {
                        Ok(Ok(record)) => {
                            let payload = shared_for_task.document_payload(record);
                            shared_for_task.emit(UiEvent::ReaderDocument(Box::new(payload)));
                            shared_for_task.reader_updated();
                        }
                        Ok(Err(error)) => {
                            shared_for_task.emit(UiEvent::ReaderError(error.to_string()));
                        }
                        Err(error) => {
                            shared_for_task
                                .emit(UiEvent::ReaderError(format!("Save task failed: {error}")));
                        }
                    }
                });
            }
            Command::GetExtraction(id) => {
                let shared = shared.clone();
                tokio::spawn(async move {
                    let reader = Arc::clone(&shared.reader);
                    let shared_for_doc = shared.clone();
                    let result = tokio::task::spawn_blocking(move || {
                        let record = reader.require_extraction(id)?;
                        Ok::<_, LarpyError>(shared_for_doc.document_payload(record))
                    })
                    .await;
                    match result {
                        Ok(Ok(payload)) => {
                            shared.emit(UiEvent::ReaderDocument(Box::new(payload)));
                        }
                        Ok(Err(error)) => shared.emit(UiEvent::ReaderError(error.to_string())),
                        Err(error) => shared.emit(UiEvent::ReaderError(format!(
                            "Could not load saved page: {error}"
                        ))),
                    }
                });
            }
            Command::DeleteExtraction(id) => {
                let shared = shared.clone();
                tokio::spawn(async move {
                    let reader = Arc::clone(&shared.reader);
                    let result =
                        tokio::task::spawn_blocking(move || reader.delete_extraction(id)).await;
                    match result {
                        Ok(Ok(deleted)) => {
                            shared.emit(UiEvent::ReaderDocumentDeleted(deleted));
                            shared.reader_updated();
                        }
                        Ok(Err(error)) => shared.emit(UiEvent::ReaderError(error.to_string())),
                        Err(error) => shared
                            .emit(UiEvent::ReaderError(format!("Delete task failed: {error}"))),
                    }
                });
            }
            Command::SendExtraction {
                id,
                mode,
                question,
                markdown,
            } => {
                if shared.streaming.load(Ordering::SeqCst) {
                    shared.emit(UiEvent::ErrorBanner(
                        "A reply is already being generated.".into(),
                    ));
                    continue;
                }
                if let Some(markdown) = markdown {
                    let reader = Arc::clone(&shared.reader);
                    let saved =
                        tokio::task::spawn_blocking(move || reader.update_markdown(id, &markdown))
                            .await;
                    match saved {
                        Ok(Ok(_)) => {}
                        Ok(Err(error)) => {
                            shared.emit(UiEvent::ReaderError(error.to_string()));
                            continue;
                        }
                        Err(error) => {
                            shared.emit(UiEvent::ReaderError(format!(
                                "Could not save extracted text: {error}"
                            )));
                            continue;
                        }
                    }
                }
                match shared.reader.build_turn(id, mode, question.as_deref()) {
                    Ok((content, source)) => {
                        shared.spawn_turn(content, Some(source)).await;
                    }
                    Err(error) => shared.emit(UiEvent::ReaderError(error.to_string())),
                }
            }
            Command::BeginListening => {
                if shared.voice.is_speaking() {
                    shared.speak_generation.fetch_add(1, Ordering::SeqCst);
                    let _ = shared.voice.stop_speaking().await;
                }
                match shared.voice.begin_listening().await {
                    Ok(()) => {
                        shared.state.set(AssistantState::Listening);
                        shared.emit(UiEvent::VoiceListeningStarted);
                    }
                    Err(error) => {
                        shared.emit(UiEvent::VoiceError(error.to_string()));
                        shared.state.set(AssistantState::Error);
                    }
                }
            }
            Command::EndListening => {
                // Ignore stray releases (for example after a failed start or consent modal).
                if !matches!(shared.state.current(), AssistantState::Listening) {
                    continue;
                }
                shared.state.set(AssistantState::Thinking);
                shared.emit(UiEvent::VoiceListeningStopped);
                let shared = shared.clone();
                tokio::spawn(async move {
                    match shared.voice.end_listening().await {
                        Ok(result) => {
                            let auto_send = shared.voice.should_auto_send_voice();
                            let text = result.text.clone();
                            shared.emit(UiEvent::VoiceTranscript {
                                text: text.clone(),
                                auto_sent: auto_send,
                                result,
                            });
                            if auto_send {
                                if !shared.spawn_turn(text, None).await {
                                    shared
                                        .state
                                        .set_if(AssistantState::Thinking, AssistantState::Idle);
                                }
                            } else {
                                shared
                                    .state
                                    .set_if(AssistantState::Thinking, AssistantState::Idle);
                            }
                        }
                        Err(error) => {
                            shared.emit(UiEvent::VoiceError(error.to_string()));
                            shared.state.set(AssistantState::Error);
                        }
                    }
                });
            }
            Command::CancelListening => {
                let _ = shared.voice.cancel_listening().await;
                shared.emit(UiEvent::VoiceListeningStopped);
                shared
                    .state
                    .set_if(AssistantState::Listening, AssistantState::Idle);
            }
            Command::Shutdown => {
                let active = shared.active_cancel.lock().await.clone();
                if let Some((_id, token)) = active {
                    token.cancel();
                }
                let _ = shared.voice.cancel_listening().await;
                let _ = shared.voice.stop_speaking().await;
                break;
            }
        }
    }
}

async fn runtime_model(shared: &Shared) -> String {
    shared.service.lock().await.model().to_string()
}

fn build_provider(
    secret: Option<&SecretString>,
    base_url: &str,
    timeout: Duration,
) -> Result<Arc<dyn ChatProvider>, LarpyError> {
    match secret {
        Some(key) => Ok(Arc::new(OpenAICompatibleProvider::from_parts(
            base_url,
            key.clone(),
            timeout,
        )?)),
        None => Ok(Arc::new(UnconfiguredProvider)),
    }
}

async fn apply_provider_config(
    shared: &Shared,
    runtime: &mut RuntimeConfig,
    secret: &mut SecretState,
    base_url: &str,
    model: &str,
) -> Result<(), LarpyError> {
    if shared.streaming.load(Ordering::SeqCst) {
        return Err(LarpyError::InvalidInput(
            "Cannot change provider settings while a reply is being generated.".into(),
        ));
    }
    let normalized_base = validate_base_url(base_url)?;
    let normalized_model = validate_model_id(model)?;
    let provider = build_provider(secret.key.as_ref(), &normalized_base, runtime.timeout)?;
    {
        let mut service = shared.service.lock().await;
        service.set_provider(provider);
        service.set_model(&normalized_model)?;
    }
    runtime.base_url = normalized_base.clone();
    runtime.model = normalized_model.clone();
    if let Ok(mut preferences) = shared.store.load_preferences() {
        preferences.base_url_override = Some(normalized_base);
        preferences.model_override = Some(normalized_model);
        let _ = shared.store.save_preferences(&preferences);
    }
    Ok(())
}

pub fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

// Keep Role/ConnectionTestResult imported for future event extensions.
#[allow(dead_code)]
fn _type_anchors(_: Role, _: ConnectionTestResult, _: PathBuf) {}
