//! Provider-neutral domain models.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::LarpyError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }

    pub fn parse(value: &str) -> Result<Self, LarpyError> {
        match value {
            "system" => Ok(Self::System),
            "user" => Ok(Self::User),
            "assistant" => Ok(Self::Assistant),
            _ => Err(LarpyError::Storage(
                "The conversation database contains an invalid message role.".into(),
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

impl ChatMessage {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: i64,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub conversation: Conversation,
    pub message_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSource {
    pub kind: String,
    pub label: String,
    pub extraction_id: Option<i64>,
}

impl MessageSource {
    pub fn new(
        kind: impl Into<String>,
        label: impl Into<String>,
        extraction_id: Option<i64>,
    ) -> Self {
        Self {
            kind: kind.into(),
            label: label.into(),
            extraction_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: i64,
    pub conversation_id: i64,
    pub role: Role,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub source: Option<MessageSource>,
}

impl StoredMessage {
    pub fn to_chat_message(&self) -> ChatMessage {
        ChatMessage::new(self.role, self.content.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    TextDelta { text: String },
    StreamComplete { finish_reason: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionTestResult {
    pub model: String,
    pub reply: String,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProviderCapabilities {
    pub supports_streaming: bool,
    pub supports_vision: bool,
    pub supports_reasoning: bool,
}

impl ProviderCapabilities {
    pub fn text_only_streaming() -> Self {
        Self {
            supports_streaming: true,
            supports_vision: false,
            supports_reasoning: false,
        }
    }
}

/// Failure of a streaming turn, preserving any partial text for display.
#[derive(Debug, Clone, PartialEq)]
pub enum TurnFailure {
    Cancelled { partial: String },
    Failed { error: LarpyError, partial: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionStatus {
    Captured,
    Ready,
    Failed,
    Sent,
}

impl ExtractionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Captured => "captured",
            Self::Ready => "ready",
            Self::Failed => "failed",
            Self::Sent => "sent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderMode {
    Explain,
    MathTutor,
    Solve,
    Notes,
    Quiz,
    Ask,
}

impl ReaderMode {
    pub const ALL: [Self; 6] = [
        Self::Explain,
        Self::MathTutor,
        Self::Solve,
        Self::Notes,
        Self::Quiz,
        Self::Ask,
    ];

    pub fn parse(value: &str) -> Result<Self, LarpyError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "explain" => Ok(Self::Explain),
            "math_tutor" => Ok(Self::MathTutor),
            "solve" => Ok(Self::Solve),
            "notes" => Ok(Self::Notes),
            "quiz" => Ok(Self::Quiz),
            "ask" => Ok(Self::Ask),
            other => Err(LarpyError::InvalidInput(format!(
                "Unknown reader mode {other:?}. Expected one of: explain, math_tutor, solve, notes, quiz, ask."
            ))),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Explain => "explain",
            Self::MathTutor => "math_tutor",
            Self::Solve => "solve",
            Self::Notes => "notes",
            Self::Quiz => "quiz",
            Self::Ask => "ask",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Explain => "Explain",
            Self::MathTutor => "Math Tutor",
            Self::Solve => "Solve",
            Self::Notes => "Notes",
            Self::Quiz => "Quiz",
            Self::Ask => "Ask",
        }
    }

    pub fn instruction(self) -> &'static str {
        match self {
            Self::Explain => "Explain the page and its concepts clearly and accurately.",
            Self::MathTutor => {
                "Act as a math tutor. Explain every equation step by step, including the intermediate algebraic and mathematical steps, and identify the rules used."
            }
            Self::Solve => {
                "Work through the problem(s) on the page step by step and explain the reasoning. If the page does not contain a complete problem, say what is missing."
            }
            Self::Notes => {
                "Convert the page into organized, concise study notes with headings, key definitions, formulas, and a short summary."
            }
            Self::Quiz => {
                "Generate practice questions based on this page, then provide an answer key with brief explanations. Stay strictly within the extracted content."
            }
            Self::Ask => {
                "Answer the user's question about this page using the extracted content as context."
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractionBlock {
    pub order: usize,
    pub line_number: Option<i64>,
    pub kind: String,
    pub text: String,
    pub latex: Option<String>,
    pub confidence: Option<f64>,
    pub bbox: Option<[f64; 4]>,
}

impl ExtractionBlock {
    pub fn is_formula(&self) -> bool {
        self.latex.is_some() || self.kind == "inline_formula" || self.kind == "display_formula"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractionWarning {
    pub kind: String,
    pub message: String,
    pub order: Option<usize>,
    pub line_number: Option<i64>,
    pub confidence: Option<f64>,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractionRecord {
    pub id: i64,
    pub capture_id: String,
    pub conversation_id: Option<i64>,
    pub message_id: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub captured_at: DateTime<Utc>,
    pub source_kind: String,
    pub source_label: String,
    pub markdown: String,
    pub status: String,
    pub ocr_engine: String,
    pub ocr_version: Option<String>,
    pub image_path: Option<String>,
    pub image_sha256: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub blocks: Vec<ExtractionBlock>,
    pub warnings: Vec<ExtractionWarning>,
}

impl ExtractionRecord {
    pub fn warning_count(&self) -> usize {
        self.warnings.len()
    }

    pub fn preview_line(&self) -> String {
        let compact = self
            .markdown
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut result: String = compact.chars().take(120).collect();
        if compact.chars().count() > 120 {
            result.push('…');
        }
        result
    }
}

/// Input for creating a new extraction record.
#[derive(Debug, Clone)]
pub struct NewExtraction {
    pub capture_id: String,
    pub captured_at: DateTime<Utc>,
    pub source_kind: String,
    pub source_label: String,
    pub markdown: String,
    pub status: String,
    pub ocr_engine: String,
    pub ocr_version: Option<String>,
    pub image_sha256: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub blocks: Vec<ExtractionBlock>,
    pub warnings: Vec<ExtractionWarning>,
}

impl NewExtraction {
    pub fn new(
        capture_id: impl Into<String>,
        captured_at: DateTime<Utc>,
        source_kind: impl Into<String>,
        source_label: impl Into<String>,
    ) -> Self {
        Self {
            capture_id: capture_id.into(),
            captured_at,
            source_kind: source_kind.into(),
            source_label: source_label.into(),
            markdown: String::new(),
            status: ExtractionStatus::Captured.as_str().to_string(),
            ocr_engine: String::new(),
            ocr_version: None,
            image_sha256: None,
            width: None,
            height: None,
            blocks: Vec::new(),
            warnings: Vec::new(),
        }
    }
}
