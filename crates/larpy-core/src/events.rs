//! UI-facing event definitions shared by the desktop backend and views.

use crate::models::{ConnectionTestResult, ExtractionRecord, ReaderMode};
use crate::preferences::AppPreferences;
use crate::state::AssistantState;

/// Listener availability snapshot for a voice engine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EngineStatus {
    pub available: bool,
    pub engine: Option<String>,
    pub model: Option<String>,
    pub local: bool,
    pub reason: Option<String>,
    pub install_hint: Option<String>,
}

/// Result of a completed transcription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptResult {
    pub text: String,
    pub engine: String,
    pub model: Option<String>,
    pub local: bool,
    pub language: Option<String>,
}

/// Snapshot of an extraction delivered to the UI.
#[derive(Debug, Clone, PartialEq)]
pub struct ReaderDocument {
    pub record: ExtractionRecord,
}

/// High-level core events that a UI can render without knowing provider details.
#[derive(Debug, Clone, PartialEq)]
pub enum AppEvent {
    StateChanged(AssistantState),
    ReaderDocumentUpdated(ReaderDocument),
    ReaderError(String),
    Transcript(TranscriptResult),
    ConnectionTested(Result<ConnectionTestResult, String>),
    PreferencesChanged(AppPreferences),
    StudyModeRequested {
        extraction_id: i64,
        mode: ReaderMode,
    },
}
