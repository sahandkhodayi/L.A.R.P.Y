//! Iced application state, messages, update loop and subscriptions.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Utc};
use iced::keyboard::{key::Named, Key};
use iced::widget::{image, scrollable, text_editor, text_input};
use iced::{event, keyboard, time, window, Element, Event, Size, Subscription, Task, Theme};
use larpy_core::models::{
    ConnectionTestResult, Conversation, ConversationSummary, ExtractionRecord,
    ProviderCapabilities, ReaderMode, Role, StoredMessage,
};
use larpy_core::preferences::{AppPreferences, MAX_HEIGHT, MAX_WIDTH, MIN_HEIGHT, MIN_WIDTH};
use larpy_core::state::AssistantState;
use larpy_platform::PlatformInfo;
use larpy_voice::VoiceStatus;

use crate::backend::{
    BackendHandle, Bootstrap, Command, ReaderDocumentPayload, ReaderSnapshot, ReaderSummary,
    SettingsView, UiEvent,
};
use crate::theme::{iced_theme, tokens, ThemePreset, Tokens};

pub const SEARCH_INPUT_ID: &str = "larpy-conversation-search";
pub const CHAT_SCROLL_ID: &str = "larpy-chat-scroll";
pub const NARROW_BREAKPOINT: f32 = 940.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Home,
    Chat,
    Reader,
    Settings,
}

impl View {
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Chat => "Chat",
            Self::Reader => "Reader",
            Self::Settings => "Settings",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Home => "⌂",
            Self::Chat => "✦",
            Self::Reader => "▤",
            Self::Settings => "⚙",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConnectionStatus {
    NotConfigured,
    Unverified,
    Testing,
    Verified {
        model: String,
        reply: String,
        latency_ms: u64,
    },
    Failed {
        category: String,
        message: String,
        retry_after: Option<f64>,
    },
}

impl ConnectionStatus {
    pub fn short_label(&self) -> String {
        match self {
            Self::NotConfigured => "API key not configured".into(),
            Self::Unverified => "Not verified".into(),
            Self::Testing => "Testing…".into(),
            Self::Verified { model, .. } => format!("Verified · {model}"),
            Self::Failed { category, .. } => format!("Failed · {}", category_label(category)),
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::NotConfigured => {
                "Add your TokenRouter/OpenAI-compatible API key in Settings. The key is stored in the OS credential manager when available and never shown again.".into()
            }
            Self::Unverified => {
                "Reachability or model discovery alone never counts as a verified connection. Run Test connection to send a tiny real completion.".into()
            }
            Self::Testing => "Sending a tiny real completion to verify key, route and model…".into(),
            Self::Verified {
                model,
                reply,
                latency_ms,
            } => format!(
                "Real completion succeeded with model {model} in {latency_ms} ms. Reply: {reply}"
            ),
            Self::Failed {
                message,
                retry_after,
                ..
            } => match retry_after {
                Some(seconds) => format!("{message} Retry after {seconds:.1} seconds."),
                None => message.clone(),
            },
        }
    }
}

pub fn category_label(category: &str) -> &'static str {
    match category {
        "auth" => "Authentication",
        "rate_limit" => "Rate limit",
        "connection" => "Network / timeout",
        "response" => "Invalid response",
        "http" => "HTTP error",
        "config" => "Configuration",
        "invalid_input" => "Invalid input",
        _ => "Error",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct Banner {
    pub kind: BannerKind,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct UiMessage {
    pub id: Option<i64>,
    pub role: Role,
    pub content: String,
    pub source_label: Option<String>,
    pub source_kind: Option<String>,
    pub partial_not_saved: bool,
    pub streaming: bool,
    pub timestamp: String,
}

impl UiMessage {
    pub fn from_stored(message: &StoredMessage) -> Self {
        Self {
            id: Some(message.id),
            role: message.role,
            content: message.content.clone(),
            source_label: message.source.as_ref().map(|source| source.label.clone()),
            source_kind: message.source.as_ref().map(|source| source.kind.clone()),
            partial_not_saved: false,
            streaming: false,
            timestamp: format_timestamp(message.created_at),
        }
    }

    fn optimistic(role: Role, content: String, source_label: Option<String>) -> Self {
        Self {
            id: None,
            role,
            content,
            source_label,
            source_kind: None,
            partial_not_saved: false,
            streaming: false,
            timestamp: Local::now().format("%H:%M").to_string(),
        }
    }
}

pub fn format_timestamp(value: DateTime<Utc>) -> String {
    value
        .with_timezone(&Local)
        .format("%b %d · %H:%M")
        .to_string()
}

#[derive(Debug, Clone)]
pub enum Modal {
    VoiceConsent,
    ConfirmDeleteConversation { id: i64, title: String },
    ConfirmDeleteExtraction { id: i64, label: String },
    RenameConversation { id: i64, title: String },
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
pub struct FilePicker {
    pub dir: PathBuf,
    pub path_input: String,
    pub entries: Vec<FileEntry>,
    pub error: Option<String>,
}

impl FilePicker {
    pub fn load(dir: PathBuf) -> Self {
        let mut picker = Self {
            path_input: dir.to_string_lossy().to_string(),
            dir: dir.clone(),
            entries: Vec::new(),
            error: None,
        };
        match std::fs::read_dir(&dir) {
            Ok(read_dir) => {
                let mut entries = Vec::new();
                for entry in read_dir.flatten() {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue;
                    }
                    let is_dir = path.is_dir();
                    if is_dir || is_image_path(&path) {
                        entries.push(FileEntry { name, path, is_dir });
                    }
                }
                entries.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
                entries.truncate(300);
                picker.entries = entries;
            }
            Err(error) => {
                picker.error = Some(format!("Could not read this folder: {error}"));
            }
        }
        picker
    }

    pub fn navigate(&mut self, dir: PathBuf) {
        if dir.is_dir() {
            *self = Self::load(dir);
        } else {
            self.error = Some("That folder does not exist or cannot be opened.".into());
        }
    }
}

pub fn is_image_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "bmp")
    )
}

pub struct ReaderDocumentUi {
    pub record: ExtractionRecord,
    pub preview_handle: Option<image::Handle>,
}

pub struct ReaderUi {
    pub capabilities: Option<ReaderSnapshot>,
    pub summaries: Vec<ReaderSummary>,
    pub selected: Option<ReaderDocumentUi>,
    pub editor: text_editor::Content,
    pub mode: ReaderMode,
    pub question: String,
    pub busy: bool,
    pub busy_label: String,
    pub error: Option<String>,
    pub show_preview: bool,
    pub file_picker: Option<FilePicker>,
}

impl ReaderUi {
    fn new() -> Self {
        Self {
            capabilities: None,
            summaries: Vec::new(),
            selected: None,
            editor: text_editor::Content::new(),
            mode: ReaderMode::Explain,
            question: String::new(),
            busy: false,
            busy_label: String::new(),
            error: None,
            show_preview: false,
            file_picker: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    WindowResized(Size),
    FileDropped(PathBuf),
    Navigate(View),
    DismissBanner,
    // Chat / Home
    ComposerChanged(String),
    ComposerSubmit,
    HomeSubmit,
    NewChat,
    SelectConversation(i64),
    SearchChanged(String),
    RequestRenameConversation(i64),
    RenameTitleChanged(String),
    ConfirmRename,
    RequestDeleteConversation(i64),
    ConfirmDeleteConversation,
    StopGeneration,
    UseSuggestion(String),
    CopyText(String),
    // Global shortcuts
    FocusSearch,
    GlobalEscape,
    // Modal
    CloseModal,
    ConsentAllow,
    ConsentCancel,
    // Settings / provider
    BaseUrlChanged(String),
    ModelChanged(String),
    ApiKeyChanged(String),
    SaveProvider,
    SaveApiKey,
    TestConnection,
    DiscoverModels,
    SelectModel(String),
    ThemeSelected(ThemePreset),
    ReducedMotionToggled(bool),
    VoiceEnabledToggled(bool),
    AutoSpeakToggled(bool),
    TtsMutedToggled(bool),
    TtsRateChanged(f64),
    LanguageSelected(String),
    TtsVoiceChanged(String),
    AutoSendVoiceToggled(bool),
    SavePreferences,
    RevokeVoiceConsent,
    ReviewVoiceConsent,
    // Voice
    ToggleVoice,
    PushToTalkPressed,
    PushToTalkReleased,
    CancelListening,
    StopSpeaking,
    // Reader
    ReaderOpenFilePicker,
    FilePickerNavigate(PathBuf),
    FilePickerUp,
    FilePickerPathChanged(String),
    FilePickerGo,
    FilePickerChoose(PathBuf),
    FilePickerCancel,
    ReaderCaptureScreen,
    ReaderRunOcr,
    ReaderSelectSaved(i64),
    ReaderEditorAction(text_editor::Action),
    ReaderModeSelected(ReaderMode),
    ReaderQuestionChanged(String),
    ReaderTogglePreview,
    ReaderSave,
    ReaderSend,
    RequestDeleteExtraction(i64),
    ConfirmDeleteExtraction,
}

pub struct App {
    pub(crate) backend: BackendHandle,
    pub(crate) bootstrapped: bool,
    pub(crate) fatal_error: Option<String>,
    pub(crate) view: View,
    pub(crate) window_size: Size,
    pub(crate) narrow: bool,
    pub(crate) animation_phase: f32,
    pub(crate) tick_count: u64,
    pub(crate) geometry_dirty: bool,
    pub(crate) settings_view: Option<SettingsView>,
    pub(crate) preferences: AppPreferences,
    pub(crate) platform: Option<PlatformInfo>,
    pub(crate) voice_status: Option<VoiceStatus>,
    pub(crate) assistant_state: AssistantState,
    pub(crate) banner: Option<Banner>,
    pub(crate) modal: Option<Modal>,
    // provider settings form
    pub(crate) form_base_url: String,
    pub(crate) form_model: String,
    pub(crate) api_key_input: String,
    pub(crate) connection_status: ConnectionStatus,
    pub(crate) testing_connection: bool,
    pub(crate) discovering_models: bool,
    pub(crate) discovered_models: Vec<String>,
    pub(crate) discovery_error: Option<String>,
    // conversations
    pub(crate) conversations: Vec<ConversationSummary>,
    pub(crate) search_results: Option<Vec<ConversationSummary>>,
    pub(crate) active_conversation: Option<Conversation>,
    pub(crate) messages: Vec<UiMessage>,
    pub(crate) composer: String,
    pub(crate) search_query: String,
    pub(crate) streaming: bool,
    pub(crate) active_turn_id: Option<u64>,
    pub(crate) model: String,
    pub(crate) capabilities: ProviderCapabilities,
    pub(crate) chat_error: Option<String>,
    // voice ui
    pub(crate) voice_listening: bool,
    pub(crate) ptt_active: bool,
    // reader
    pub(crate) reader: ReaderUi,
}

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        crate::views::view(self)
    }

    pub fn new(
        settings: larpy_core::Settings,
        env: std::collections::HashMap<String, String>,
    ) -> (Self, Task<Message>) {
        let backend = BackendHandle::spawn(settings, env);
        let app = Self {
            backend,
            bootstrapped: false,
            fatal_error: None,
            view: View::Home,
            window_size: Size::new(1180.0, 800.0),
            narrow: false,
            animation_phase: 0.0,
            tick_count: 0,
            geometry_dirty: false,
            settings_view: None,
            preferences: AppPreferences::default(),
            platform: None,
            voice_status: None,
            assistant_state: AssistantState::Idle,
            banner: None,
            modal: None,
            form_base_url: String::new(),
            form_model: String::new(),
            api_key_input: String::new(),
            connection_status: ConnectionStatus::Unverified,
            testing_connection: false,
            discovering_models: false,
            discovered_models: Vec::new(),
            discovery_error: None,
            conversations: Vec::new(),
            search_results: None,
            active_conversation: None,
            messages: Vec::new(),
            composer: String::new(),
            search_query: String::new(),
            streaming: false,
            active_turn_id: None,
            model: String::new(),
            capabilities: ProviderCapabilities::default(),
            chat_error: None,
            voice_listening: false,
            ptt_active: false,
            reader: ReaderUi::new(),
        };
        (app, Task::none())
    }

    pub fn theme(&self) -> Theme {
        iced_theme(self.preset())
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let interval = if self.preferences.reduced_motion {
            250
        } else {
            33
        };
        Subscription::batch([
            time::every(std::time::Duration::from_millis(interval)).map(|_| Message::Tick),
            event::listen_with(Self::listen_events),
            window::resize_events().map(|(_id, size)| Message::WindowResized(size)),
        ])
    }

    fn listen_events(event: Event, _status: event::Status, _window: window::Id) -> Option<Message> {
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key {
                Key::Named(Named::Escape) => Some(Message::GlobalEscape),
                Key::Character(character) => {
                    let control = modifiers.control() || modifiers.command();
                    if modifiers.shift() && control && character.as_str() == " " {
                        return Some(Message::ToggleVoice);
                    }
                    if control {
                        match character.as_str() {
                            "n" | "N" => return Some(Message::NewChat),
                            "k" | "K" => return Some(Message::FocusSearch),
                            "," => return Some(Message::Navigate(View::Settings)),
                            "1" => return Some(Message::Navigate(View::Home)),
                            "2" => return Some(Message::Navigate(View::Chat)),
                            "3" => return Some(Message::Navigate(View::Reader)),
                            "4" => return Some(Message::Navigate(View::Settings)),
                            _ => {}
                        }
                    }
                    None
                }
                _ => None,
            },
            Event::Window(window::Event::FileDropped(path)) => Some(Message::FileDropped(path)),
            _ => None,
        }
    }

    pub(crate) fn preset(&self) -> ThemePreset {
        ThemePreset::from_key(&self.preferences.theme)
    }

    pub(crate) fn tokens(&self) -> Tokens {
        tokens(self.preset())
    }

    pub(crate) fn reduced_motion(&self) -> bool {
        self.preferences.reduced_motion
    }

    pub(crate) fn credentials_configured(&self) -> bool {
        self.settings_view
            .as_ref()
            .map(|view| view.credentials_configured)
            .unwrap_or(false)
    }

    pub(crate) fn credential_source(&self) -> &str {
        self.settings_view
            .as_ref()
            .map(|view| view.credential_source.as_str())
            .unwrap_or("")
    }

    pub(crate) fn visible_conversations(&self) -> &[ConversationSummary] {
        match &self.search_results {
            Some(results) => results,
            None => &self.conversations,
        }
    }

    fn send(&self, command: Command) -> bool {
        self.backend.send(command)
    }

    fn set_banner(&mut self, kind: BannerKind, text: impl Into<String>) {
        self.banner = Some(Banner {
            kind,
            text: text.into(),
        });
    }

    fn persist_preferences(&self) {
        let _ = self.send(Command::SavePreferences(self.preferences.clone()));
    }

    fn scroll_chat() -> Task<Message> {
        scrollable::scroll_to(
            scrollable::Id::new(CHAT_SCROLL_ID),
            scrollable::AbsoluteOffset {
                x: 0.0,
                y: f32::MAX,
            },
        )
    }

    fn start_push_to_talk(&mut self) {
        if !self.preferences.voice_enabled {
            self.set_banner(
                BannerKind::Warning,
                "Voice input is disabled in Settings. Enable it to use push-to-talk.",
            );
            return;
        }
        if !self.preferences.voice_consent {
            self.modal = Some(Modal::VoiceConsent);
            return;
        }
        if self.voice_listening {
            return;
        }
        self.ptt_active = true;
        let _ = self.send(Command::BeginListening);
    }

    fn release_push_to_talk(&mut self) {
        if self.ptt_active || self.voice_listening {
            self.ptt_active = false;
            let _ = self.send(Command::EndListening);
        }
    }

    fn toggle_voice(&mut self) {
        if self.voice_listening || matches!(self.assistant_state, AssistantState::Listening) {
            self.ptt_active = false;
            let _ = self.send(Command::EndListening);
        } else {
            self.start_push_to_talk();
        }
    }

    fn sync_messages_from_snapshot(&mut self, snapshot: &crate::backend::ConversationSnapshot) {
        self.conversations = snapshot.conversations.clone();
        self.search_results = None;
        self.search_query.clear();
        self.active_conversation = snapshot.active_conversation.clone();
        self.messages = snapshot
            .messages
            .iter()
            .map(UiMessage::from_stored)
            .collect();
        self.model = snapshot.model.clone();
        self.capabilities = snapshot.capabilities;
        self.streaming = snapshot.streaming;
    }

    fn apply_bootstrap(&mut self, bootstrap: Bootstrap) {
        self.bootstrapped = true;
        self.fatal_error = None;
        self.preferences = bootstrap.preferences.clone();
        self.animation_phase = 0.0;
        self.form_base_url = bootstrap.settings.base_url.clone();
        self.form_model = bootstrap.settings.model.clone();
        self.model = bootstrap.model.clone();
        self.capabilities = bootstrap.capabilities;
        self.conversations = bootstrap.conversations.clone();
        self.active_conversation = bootstrap.active_conversation.clone();
        self.messages = bootstrap
            .messages
            .iter()
            .map(UiMessage::from_stored)
            .collect();
        self.reader.capabilities = Some(bootstrap.reader.clone());
        self.reader.summaries = bootstrap.reader.summaries.clone();
        self.voice_status = Some(bootstrap.voice.clone());
        self.platform = Some(bootstrap.platform.clone());
        self.assistant_state = bootstrap.assistant_state;
        self.connection_status = if bootstrap.settings.credentials_configured {
            ConnectionStatus::Unverified
        } else {
            ConnectionStatus::NotConfigured
        };
        self.settings_view = Some(bootstrap.settings.clone());
        if let Some(startup_error) = bootstrap.startup_error {
            self.set_banner(BannerKind::Warning, startup_error);
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => self.on_tick(),
            Message::WindowResized(size) => {
                self.window_size = size;
                self.narrow = size.width < NARROW_BREAKPOINT;
                if self.bootstrapped {
                    let width = (size.width.round() as i64)
                        .clamp(MIN_WIDTH as i64, MAX_WIDTH as i64)
                        as u32;
                    let height = (size.height.round() as i64)
                        .clamp(MIN_HEIGHT as i64, MAX_HEIGHT as i64)
                        as u32;
                    if width != self.preferences.width || height != self.preferences.height {
                        self.preferences.width = width;
                        self.preferences.height = height;
                        self.geometry_dirty = true;
                    }
                }
                Task::none()
            }
            Message::FileDropped(path) => {
                if is_image_path(&path) && path.is_file() {
                    self.view = View::Reader;
                    self.reader.error = None;
                    if let Some(picker) = self.reader.file_picker.as_mut() {
                        picker.navigate(path.parent().unwrap_or(&picker.dir).to_path_buf());
                    }
                    let _ = self.send(Command::ImportImage(path.to_string_lossy().to_string()));
                } else {
                    self.set_banner(
                        BannerKind::Warning,
                        "Drop a PNG, JPEG, WEBP or BMP image to import it in Reader.",
                    );
                }
                Task::none()
            }
            Message::Navigate(view) => {
                self.view = view;
                Task::none()
            }
            Message::DismissBanner => {
                self.banner = None;
                self.chat_error = None;
                self.reader.error = None;
                Task::none()
            }
            Message::GlobalEscape => {
                if self.modal.is_some() {
                    self.modal = None;
                } else if self.reader.file_picker.is_some() {
                    self.reader.file_picker = None;
                } else if matches!(self.assistant_state, AssistantState::Speaking) {
                    self.ptt_active = false;
                    let _ = self.send(Command::StopSpeaking);
                } else if self.streaming {
                    let _ = self.send(Command::CancelTurn);
                } else if self.voice_listening {
                    let _ = self.send(Command::CancelListening);
                } else if self.banner.is_some() {
                    self.banner = None;
                }
                Task::none()
            }
            Message::CloseModal => {
                self.modal = None;
                Task::none()
            }
            Message::ConsentAllow => {
                self.modal = None;
                self.preferences.voice_consent = true;
                self.preferences.voice_enabled = true;
                self.persist_preferences();
                self.set_banner(
                    BannerKind::Info,
                    "Microphone consent granted. Hold the push-to-talk button to talk; audio is recorded only while active and transcribed locally.",
                );
                Task::none()
            }
            Message::ConsentCancel => {
                self.modal = None;
                self.ptt_active = false;
                Task::none()
            }
            Message::ComposerChanged(value) => {
                self.composer = value;
                Task::none()
            }
            Message::ComposerSubmit => self.submit_message(false),
            Message::HomeSubmit => self.submit_message(true),
            Message::NewChat => {
                if self.streaming {
                    self.set_banner(
                        BannerKind::Warning,
                        "Stop the current reply before starting a new conversation.",
                    );
                    return Task::none();
                }
                self.view = View::Chat;
                self.chat_error = None;
                let _ = self.send(Command::NewConversation);
                Task::none()
            }
            Message::SelectConversation(id) => {
                if self.streaming {
                    self.set_banner(
                        BannerKind::Warning,
                        "Stop the current reply before switching conversations.",
                    );
                    return Task::none();
                }
                self.view = View::Chat;
                self.chat_error = None;
                let _ = self.send(Command::LoadConversation(id));
                Task::none()
            }
            Message::SearchChanged(query) => {
                self.search_query = query.clone();
                let _ = self.send(Command::SearchConversations(query));
                Task::none()
            }
            Message::RequestRenameConversation(id) => {
                if let Some(summary) = self
                    .conversations
                    .iter()
                    .find(|summary| summary.conversation.id == id)
                {
                    self.modal = Some(Modal::RenameConversation {
                        id,
                        title: summary.conversation.title.clone(),
                    });
                }
                Task::none()
            }
            Message::RenameTitleChanged(title) => {
                if let Some(Modal::RenameConversation { title: current, .. }) = self.modal.as_mut()
                {
                    *current = title;
                }
                Task::none()
            }
            Message::ConfirmRename => {
                if let Some(Modal::RenameConversation { id, title }) = self.modal.clone() {
                    let _ = self.send(Command::RenameConversation { id, title });
                    self.modal = None;
                }
                Task::none()
            }
            Message::RequestDeleteConversation(id) => {
                if let Some(summary) = self
                    .conversations
                    .iter()
                    .find(|summary| summary.conversation.id == id)
                {
                    self.modal = Some(Modal::ConfirmDeleteConversation {
                        id,
                        title: summary.conversation.title.clone(),
                    });
                }
                Task::none()
            }
            Message::ConfirmDeleteConversation => {
                if let Some(Modal::ConfirmDeleteConversation { id, .. }) = self.modal.clone() {
                    let _ = self.send(Command::DeleteConversation(id));
                    self.modal = None;
                }
                Task::none()
            }
            Message::StopGeneration => {
                let _ = self.send(Command::CancelTurn);
                Task::none()
            }
            Message::UseSuggestion(text) => {
                self.composer = text;
                self.view = View::Chat;
                Task::none()
            }
            Message::CopyText(text) => iced::clipboard::write(text),
            Message::FocusSearch => {
                self.view = View::Chat;
                text_input::focus::<Message>(SEARCH_INPUT_ID)
            }
            Message::BaseUrlChanged(value) => {
                self.form_base_url = value;
                if matches!(self.connection_status, ConnectionStatus::Verified { .. }) {
                    self.connection_status = ConnectionStatus::Unverified;
                }
                Task::none()
            }
            Message::ModelChanged(value) => {
                self.form_model = value;
                self.discovered_models.clear();
                self.discovery_error = None;
                if matches!(self.connection_status, ConnectionStatus::Verified { .. }) {
                    self.connection_status = ConnectionStatus::Unverified;
                }
                Task::none()
            }
            Message::ApiKeyChanged(value) => {
                self.api_key_input = value;
                Task::none()
            }
            Message::SaveProvider => {
                let _ = self.send(Command::UpdateProvider {
                    base_url: self.form_base_url.clone(),
                    model: self.form_model.clone(),
                });
                Task::none()
            }
            Message::SaveApiKey => {
                let key = self.api_key_input.trim().to_string();
                if key.is_empty() {
                    self.set_banner(BannerKind::Warning, "Enter an API key before saving.");
                    return Task::none();
                }
                self.api_key_input.clear();
                let secret = larpy_core::SecretString::new(key);
                let _ = self.send(Command::SaveApiKey { key: secret });
                Task::none()
            }
            Message::TestConnection => {
                self.testing_connection = true;
                self.connection_status = ConnectionStatus::Testing;
                let _ = self.send(Command::TestConnection {
                    base_url: self.form_base_url.clone(),
                    model: self.form_model.clone(),
                });
                Task::none()
            }
            Message::DiscoverModels => {
                self.discovering_models = true;
                self.discovery_error = None;
                let _ = self.send(Command::ListModels {
                    base_url: self.form_base_url.clone(),
                    model: self.form_model.clone(),
                });
                Task::none()
            }
            Message::SelectModel(model) => {
                self.form_model = model;
                if matches!(self.connection_status, ConnectionStatus::Verified { .. }) {
                    self.connection_status = ConnectionStatus::Unverified;
                }
                Task::none()
            }
            Message::ThemeSelected(preset) => {
                self.preferences.theme = preset.key().to_string();
                self.persist_preferences();
                Task::none()
            }
            Message::ReducedMotionToggled(value) => {
                self.preferences.reduced_motion = value;
                if value {
                    self.animation_phase = 0.0;
                }
                self.persist_preferences();
                Task::none()
            }
            Message::VoiceEnabledToggled(value) => {
                self.preferences.voice_enabled = value;
                self.persist_preferences();
                Task::none()
            }
            Message::AutoSpeakToggled(value) => {
                self.preferences.auto_speak = value;
                self.persist_preferences();
                Task::none()
            }
            Message::TtsMutedToggled(value) => {
                self.preferences.tts_muted = value;
                self.persist_preferences();
                Task::none()
            }
            Message::TtsRateChanged(value) => {
                self.preferences.tts_rate = value;
                Task::none()
            }
            Message::LanguageSelected(language) => {
                self.preferences.stt_language = language;
                self.persist_preferences();
                Task::none()
            }
            Message::TtsVoiceChanged(value) => {
                self.preferences.tts_voice = value;
                Task::none()
            }
            Message::AutoSendVoiceToggled(value) => {
                self.preferences.auto_send_voice = value;
                self.persist_preferences();
                Task::none()
            }
            Message::SavePreferences => {
                self.persist_preferences();
                self.set_banner(BannerKind::Info, "Preferences saved locally.");
                Task::none()
            }
            Message::RevokeVoiceConsent => {
                self.preferences.voice_consent = false;
                self.persist_preferences();
                self.set_banner(
                    BannerKind::Info,
                    "Microphone consent revoked. Push-to-talk will ask for consent again.",
                );
                Task::none()
            }
            Message::ReviewVoiceConsent => {
                self.modal = Some(Modal::VoiceConsent);
                Task::none()
            }
            Message::ToggleVoice => {
                self.toggle_voice();
                Task::none()
            }
            Message::PushToTalkPressed => {
                self.start_push_to_talk();
                Task::none()
            }
            Message::PushToTalkReleased => {
                self.release_push_to_talk();
                Task::none()
            }
            Message::CancelListening => {
                self.ptt_active = false;
                let _ = self.send(Command::CancelListening);
                Task::none()
            }
            Message::StopSpeaking => {
                let _ = self.send(Command::StopSpeaking);
                Task::none()
            }
            Message::ReaderOpenFilePicker => {
                let start = self
                    .reader
                    .selected
                    .as_ref()
                    .and_then(|doc| doc.record.image_path.as_ref())
                    .and_then(|path| Path::new(path).parent().map(Path::to_path_buf))
                    .filter(|path| path.is_dir())
                    .or_else(|| {
                        self.reader
                            .file_picker
                            .as_ref()
                            .map(|picker| picker.dir.clone())
                    })
                    .unwrap_or_else(default_picker_dir);
                self.reader.file_picker = Some(FilePicker::load(start));
                Task::none()
            }
            Message::FilePickerNavigate(dir) => {
                if let Some(picker) = self.reader.file_picker.as_mut() {
                    picker.navigate(dir);
                }
                Task::none()
            }
            Message::FilePickerUp => {
                if let Some(picker) = self.reader.file_picker.as_mut() {
                    if let Some(parent) = picker.dir.parent() {
                        let parent = parent.to_path_buf();
                        picker.navigate(parent);
                    }
                }
                Task::none()
            }
            Message::FilePickerPathChanged(value) => {
                if let Some(picker) = self.reader.file_picker.as_mut() {
                    picker.path_input = value;
                }
                Task::none()
            }
            Message::FilePickerGo => {
                if let Some(picker) = self.reader.file_picker.as_mut() {
                    let raw = picker.path_input.trim().to_string();
                    if raw.is_empty() {
                        picker.error = Some("Enter a folder path.".into());
                    } else {
                        let expanded = larpy_core::config::expand_tilde(&raw);
                        picker.navigate(expanded);
                    }
                }
                Task::none()
            }
            Message::FilePickerChoose(path) => {
                if path.is_file() && is_image_path(&path) {
                    self.reader.file_picker = None;
                    self.reader.error = None;
                    self.view = View::Reader;
                    let _ = self.send(Command::ImportImage(path.to_string_lossy().to_string()));
                } else if path.is_dir() {
                    if let Some(picker) = self.reader.file_picker.as_mut() {
                        picker.navigate(path);
                    }
                } else if let Some(picker) = self.reader.file_picker.as_mut() {
                    picker.error = Some("Choose a PNG, JPEG, WEBP or BMP image file.".into());
                }
                Task::none()
            }
            Message::FilePickerCancel => {
                self.reader.file_picker = None;
                Task::none()
            }
            Message::ReaderCaptureScreen => {
                self.reader.error = None;
                let _ = self.send(Command::CaptureScreen);
                Task::none()
            }
            Message::ReaderRunOcr => {
                self.reader.error = None;
                if let Some(selected) = &self.reader.selected {
                    let _ = self.send(Command::RunOcr(selected.record.id));
                } else {
                    self.reader.error = Some("Import or capture a page before running OCR.".into());
                }
                Task::none()
            }
            Message::ReaderSelectSaved(id) => {
                self.reader.error = None;
                let _ = self.send(Command::GetExtraction(id));
                Task::none()
            }
            Message::ReaderEditorAction(action) => {
                self.reader.editor.perform(action);
                Task::none()
            }
            Message::ReaderModeSelected(mode) => {
                self.reader.mode = mode;
                Task::none()
            }
            Message::ReaderQuestionChanged(value) => {
                self.reader.question = value;
                Task::none()
            }
            Message::ReaderTogglePreview => {
                self.reader.show_preview = !self.reader.show_preview;
                Task::none()
            }
            Message::ReaderSave => {
                if let Some(selected) = &self.reader.selected {
                    let markdown = self.reader.editor.text();
                    let id = selected.record.id;
                    self.reader.error = None;
                    let _ = self.send(Command::SaveExtraction { id, markdown });
                }
                Task::none()
            }
            Message::ReaderSend => {
                let Some(selected) = &self.reader.selected else {
                    self.reader.error = Some("Nothing to send yet.".into());
                    return Task::none();
                };
                let id = selected.record.id;
                let markdown = self.reader.editor.text();
                if markdown.trim().is_empty() {
                    self.reader.error = Some(
                        "Run OCR or type extracted text before sending this page to the model."
                            .into(),
                    );
                    return Task::none();
                }
                let question = self.reader.question.trim().to_string();
                if self.reader.mode == ReaderMode::Ask && question.is_empty() {
                    self.reader.error = Some("Enter a question about this page.".into());
                    return Task::none();
                }
                if self.streaming {
                    self.set_banner(
                        BannerKind::Warning,
                        "Stop the current reply before sending another request.",
                    );
                    return Task::none();
                }
                self.reader.error = None;
                self.view = View::Chat;
                let _ = self.send(Command::SendExtraction {
                    id,
                    mode: self.reader.mode,
                    question: (!question.is_empty()).then_some(question),
                    markdown: Some(markdown),
                });
                Task::none()
            }
            Message::RequestDeleteExtraction(id) => {
                if let Some(summary) = self.reader.summaries.iter().find(|item| item.id == id) {
                    self.modal = Some(Modal::ConfirmDeleteExtraction {
                        id,
                        label: summary.source_label.clone(),
                    });
                }
                Task::none()
            }
            Message::ConfirmDeleteExtraction => {
                if let Some(Modal::ConfirmDeleteExtraction { id, .. }) = self.modal.clone() {
                    let _ = self.send(Command::DeleteExtraction(id));
                    self.modal = None;
                }
                Task::none()
            }
        }
    }

    fn submit_message(&mut self, from_home: bool) -> Task<Message> {
        if self.streaming {
            self.set_banner(
                BannerKind::Warning,
                "A reply is already being generated. Stop it first or wait for it to finish.",
            );
            return Task::none();
        }
        let text = self.composer.trim().to_string();
        if text.is_empty() {
            return Task::none();
        }
        self.composer.clear();
        self.view = View::Chat;
        self.chat_error = None;
        if from_home {
            self.view = View::Chat;
        }
        let _ = self.send(Command::SendMessage(text));
        Self::scroll_chat()
    }

    fn on_tick(&mut self) -> Task<Message> {
        self.tick_count = self.tick_count.wrapping_add(1);
        if !self.preferences.reduced_motion {
            self.animation_phase = (self.animation_phase + 0.033) % 240.0;
        }
        let events = self.backend.drain_events();
        let mut tasks: Vec<Task<Message>> = Vec::new();
        for event in events {
            let task = self.handle_backend_event(event);
            tasks.push(task);
        }
        if self.geometry_dirty && self.tick_count.wrapping_rem(60) == 0 {
            self.geometry_dirty = false;
            if self.bootstrapped {
                self.persist_preferences();
            }
        }
        if self.streaming && self.tick_count.wrapping_rem(15) == 0 {
            tasks.push(Self::scroll_chat());
        }
        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    fn handle_backend_event(&mut self, event: UiEvent) -> Task<Message> {
        match event {
            UiEvent::Bootstrapped(bootstrap) => {
                self.apply_bootstrap(*bootstrap);
                Task::none()
            }
            UiEvent::Fatal(message) => {
                self.fatal_error = Some(message);
                self.bootstrapped = false;
                Task::none()
            }
            UiEvent::ConversationSnapshot(snapshot) => {
                self.sync_messages_from_snapshot(&snapshot);
                self.chat_error = None;
                Task::none()
            }
            UiEvent::ConversationList(list) => {
                if self.search_query.trim().is_empty() {
                    self.search_results = None;
                    self.conversations = list;
                } else {
                    self.search_results = Some(list);
                }
                Task::none()
            }
            UiEvent::TurnStarted {
                turn_id,
                user_text,
                source,
            } => {
                self.streaming = true;
                self.active_turn_id = Some(turn_id);
                self.chat_error = None;
                if self.search_query.trim().is_empty() {
                    self.search_results = None;
                }
                let source_label = source.as_ref().map(|source| source.label.clone());
                self.messages
                    .push(UiMessage::optimistic(Role::User, user_text, source_label));
                self.messages.push(UiMessage {
                    id: None,
                    role: Role::Assistant,
                    content: String::new(),
                    source_label: None,
                    source_kind: None,
                    partial_not_saved: false,
                    streaming: true,
                    timestamp: Local::now().format("%H:%M").to_string(),
                });
                Self::scroll_chat()
            }
            UiEvent::TextDelta { turn_id, delta } => {
                if self.active_turn_id == Some(turn_id) {
                    if let Some(message) = self
                        .messages
                        .iter_mut()
                        .rev()
                        .find(|message| message.streaming)
                    {
                        message.content.push_str(&delta);
                    } else {
                        self.messages.push(UiMessage {
                            id: None,
                            role: Role::Assistant,
                            content: delta,
                            source_label: None,
                            source_kind: None,
                            partial_not_saved: false,
                            streaming: true,
                            timestamp: Local::now().format("%H:%M").to_string(),
                        });
                    }
                }
                Task::none()
            }
            UiEvent::TurnComplete { turn_id, snapshot } => {
                if self.active_turn_id == Some(turn_id) || self.active_turn_id.is_none() {
                    self.active_turn_id = None;
                }
                self.sync_messages_from_snapshot(&snapshot);
                self.chat_error = None;
                Self::scroll_chat()
            }
            UiEvent::TurnCancelled {
                turn_id,
                partial,
                snapshot,
            } => {
                if self.active_turn_id == Some(turn_id) {
                    self.active_turn_id = None;
                }
                self.sync_messages_from_snapshot(&snapshot);
                if !partial.is_empty() {
                    self.messages.push(UiMessage {
                        id: None,
                        role: Role::Assistant,
                        content: partial.clone(),
                        source_label: None,
                        source_kind: None,
                        partial_not_saved: true,
                        streaming: false,
                        timestamp: Local::now().format("%H:%M").to_string(),
                    });
                }
                self.chat_error = Some("Generation stopped. Partial reply is not saved.".into());
                self.set_banner(
                    BannerKind::Info,
                    "Generation stopped. Partial replies stay visible but are never saved.",
                );
                Self::scroll_chat()
            }
            UiEvent::TurnFailed {
                turn_id,
                message,
                partial,
                offline,
                snapshot,
            } => {
                if self.active_turn_id == Some(turn_id) {
                    self.active_turn_id = None;
                }
                self.sync_messages_from_snapshot(&snapshot);
                if !partial.is_empty() {
                    self.messages.push(UiMessage {
                        id: None,
                        role: Role::Assistant,
                        content: partial,
                        source_label: None,
                        source_kind: None,
                        partial_not_saved: true,
                        streaming: false,
                        timestamp: Local::now().format("%H:%M").to_string(),
                    });
                }
                self.chat_error = Some(message.clone());
                let banner_text = if offline && !message.to_ascii_lowercase().contains("offline") {
                    format!("Offline · {message}")
                } else {
                    message
                };
                self.set_banner(BannerKind::Error, banner_text);
                Self::scroll_chat()
            }
            UiEvent::StateChanged(state) => {
                self.assistant_state = state;
                if state != AssistantState::Listening {
                    self.voice_listening = false;
                }
                Task::none()
            }
            UiEvent::ConnectionTestFinished(result) => {
                self.testing_connection = false;
                match result {
                    Ok(ConnectionTestResult {
                        model,
                        reply,
                        latency_ms,
                    }) => {
                        self.connection_status = ConnectionStatus::Verified {
                            model: model.clone(),
                            reply,
                            latency_ms,
                        };
                        self.set_banner(
                            BannerKind::Info,
                            format!("Connection verified with a real completion ({model}, {latency_ms} ms)."),
                        );
                    }
                    Err(error) => {
                        self.connection_status = ConnectionStatus::Failed {
                            category: error.category.clone(),
                            message: error.message.clone(),
                            retry_after: error.retry_after,
                        };
                        if error.category == "config" {
                            self.set_banner(BannerKind::Warning, error.message);
                        }
                    }
                }
                Task::none()
            }
            UiEvent::ModelsDiscovered {
                models,
                model,
                error,
            } => {
                self.discovering_models = false;
                if let Some(error) = error {
                    self.discovered_models.clear();
                    self.discovery_error = Some(error.message.clone());
                    self.set_banner(BannerKind::Warning, error.message);
                } else {
                    self.discovery_error = None;
                    self.set_banner(
                        BannerKind::Info,
                        format!(
                            "Loaded {} models. Discovery does not verify connectivity — run Test connection for that.",
                            models.len()
                        ),
                    );
                    self.discovered_models = models;
                    if !model.is_empty() {
                        // Keep the user's typed model; only update if empty.
                        if self.form_model.trim().is_empty() {
                            self.form_model = model;
                        }
                    }
                }
                Task::none()
            }
            UiEvent::ProviderUpdated {
                base_url,
                model,
                credentials_configured,
                credential_source,
            } => {
                let changed = self.form_base_url != base_url || self.form_model != model;
                self.form_base_url = base_url.clone();
                self.form_model = model.clone();
                self.model = model.clone();
                self.preferences.base_url_override = Some(base_url.clone());
                self.preferences.model_override = Some(model.clone());
                if let Some(settings) = self.settings_view.as_mut() {
                    settings.base_url = base_url;
                    settings.model = model;
                    settings.credentials_configured = credentials_configured;
                    settings.credential_source = credential_source;
                }
                if !credentials_configured {
                    self.connection_status = ConnectionStatus::NotConfigured;
                } else if changed
                    && matches!(self.connection_status, ConnectionStatus::Verified { .. })
                {
                    self.connection_status = ConnectionStatus::Unverified;
                }
                Task::none()
            }
            UiEvent::CredentialsUpdated {
                configured,
                source,
                warning,
            } => {
                if let Some(settings) = self.settings_view.as_mut() {
                    settings.credentials_configured = configured;
                    settings.credential_source = source;
                }
                self.connection_status = if configured {
                    ConnectionStatus::Unverified
                } else {
                    ConnectionStatus::NotConfigured
                };
                if let Some(warning) = warning {
                    self.set_banner(BannerKind::Warning, warning);
                } else if configured {
                    self.set_banner(
                        BannerKind::Info,
                        "API key saved to the OS credential store. Run Test connection to verify it.",
                    );
                }
                Task::none()
            }
            UiEvent::PreferencesSaved(preferences) => {
                self.preferences = preferences;
                if self.preferences.reduced_motion {
                    self.animation_phase = 0.0;
                }
                Task::none()
            }
            UiEvent::ReaderUpdated(snapshot) => {
                if self.reader.selected.is_some() {
                    let selected_id = self.reader.selected.as_ref().map(|doc| doc.record.id);
                    if let Some(id) = selected_id {
                        if !snapshot.summaries.iter().any(|summary| summary.id == id) {
                            self.reader.selected = None;
                            self.reader.editor = text_editor::Content::new();
                        }
                    }
                }
                self.reader.capabilities = Some(snapshot.clone());
                self.reader.summaries = snapshot.summaries;
                Task::none()
            }
            UiEvent::ReaderDocument(payload) => {
                self.apply_reader_document(*payload);
                Task::none()
            }
            UiEvent::ReaderDocumentDeleted(id) => {
                if self.reader.selected.as_ref().map(|doc| doc.record.id) == Some(id) {
                    self.reader.selected = None;
                    self.reader.editor = text_editor::Content::new();
                }
                Task::none()
            }
            UiEvent::ReaderBusy(busy, label) => {
                self.reader.busy = busy;
                self.reader.busy_label = label;
                if !busy {
                    self.reader.busy_label.clear();
                }
                Task::none()
            }
            UiEvent::ReaderError(message) => {
                self.reader.error = Some(message.clone());
                if self.view != View::Reader {
                    self.set_banner(BannerKind::Error, message);
                }
                Task::none()
            }
            UiEvent::VoiceListeningStarted => {
                self.voice_listening = true;
                self.ptt_active = true;
                Task::none()
            }
            UiEvent::VoiceListeningStopped => {
                self.voice_listening = false;
                self.ptt_active = false;
                Task::none()
            }
            UiEvent::VoiceTranscript {
                text,
                auto_sent,
                result: _,
            } => {
                self.voice_listening = false;
                self.ptt_active = false;
                if auto_sent {
                    self.view = View::Chat;
                    self.set_banner(BannerKind::Info, "Voice transcript sent to the model.");
                } else {
                    self.composer = text;
                    self.view = View::Chat;
                    self.set_banner(
                        BannerKind::Info,
                        "Transcript ready in the composer — review and press Enter to send.",
                    );
                }
                Task::none()
            }
            UiEvent::VoiceError(message) => {
                self.voice_listening = false;
                self.ptt_active = false;
                self.set_banner(BannerKind::Warning, message);
                Task::none()
            }
            UiEvent::ErrorBanner(message) => {
                self.set_banner(BannerKind::Error, message);
                Task::none()
            }
            UiEvent::Notice(message) => {
                self.set_banner(BannerKind::Info, message);
                Task::none()
            }
        }
    }

    fn apply_reader_document(&mut self, payload: ReaderDocumentPayload) {
        let markdown = payload.record.markdown.clone();
        let preview_handle = payload.preview_png.map(image::Handle::from_bytes);
        let same_document = self
            .reader
            .selected
            .as_ref()
            .map(|doc| doc.record.id == payload.record.id)
            .unwrap_or(false);
        if !same_document {
            self.reader.mode = ReaderMode::Explain;
            self.reader.question.clear();
            self.reader.show_preview = false;
        }
        self.reader.editor = text_editor::Content::with_text(&markdown);
        self.reader.selected = Some(ReaderDocumentUi {
            record: payload.record,
            preview_handle,
        });
        self.reader.error = None;
    }
}

fn default_picker_dir() -> PathBuf {
    let home = larpy_core::config::home_dir();
    for candidate in [home.join("Pictures"), home.join("Desktop"), home.clone()] {
        if candidate.is_dir() {
            return candidate;
        }
    }
    std::env::current_dir().unwrap_or(home)
}

pub fn view(app: &App) -> Element<'_, Message> {
    crate::views::view(app)
}
