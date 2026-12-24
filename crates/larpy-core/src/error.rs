//! User-facing error hierarchy used across all L.A.R.P.Y. crates.

use thiserror::Error;

/// Structured, user-displayable errors. Messages never include secrets.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum LarpyError {
    #[error("Configuration error: {0}")]
    Config(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Storage error: {0}")]
    Storage(String),
    #[error("Conversation not found: {0}")]
    ConversationNotFound(String),
    #[error("Saved page not found: {0}")]
    ExtractionNotFound(String),
    #[error("Authentication failed: {0}")]
    ProviderAuth(String),
    #[error("Rate limit exceeded: {message}")]
    ProviderRateLimit {
        message: String,
        retry_after: Option<f64>,
    },
    #[error("Connection error: {0}")]
    ProviderConnection(String),
    #[error("Provider response error: {0}")]
    ProviderResponse(String),
    #[error("Provider request failed (HTTP {status}): {message}")]
    ProviderHttp { status: u16, message: String },
    #[error("Capture error: {0}")]
    Capture(String),
    #[error("OCR error: {0}")]
    Ocr(String),
    #[error("OCR unavailable: {0}")]
    OcrUnavailable(String),
    #[error("Voice error: {0}")]
    Voice(String),
    #[error("Voice unavailable: {0}")]
    VoiceUnavailable(String),
    #[error("Secret storage error: {0}")]
    Secret(String),
    #[error("Platform error: {0}")]
    Platform(String),
    #[error("Cancelled")]
    Cancelled,
}

impl LarpyError {
    /// Short machine-readable category used by diagnostics and tests.
    pub fn category(&self) -> &'static str {
        match self {
            Self::Config(_) => "config",
            Self::InvalidInput(_) => "invalid_input",
            Self::Storage(_) => "storage",
            Self::ConversationNotFound(_) => "conversation_not_found",
            Self::ExtractionNotFound(_) => "extraction_not_found",
            Self::ProviderAuth(_) => "auth",
            Self::ProviderRateLimit { .. } => "rate_limit",
            Self::ProviderConnection(_) => "connection",
            Self::ProviderResponse(_) => "response",
            Self::ProviderHttp { .. } => "http",
            Self::Capture(_) => "capture",
            Self::Ocr(_) => "ocr",
            Self::OcrUnavailable(_) => "ocr_unavailable",
            Self::Voice(_) => "voice",
            Self::VoiceUnavailable(_) => "voice_unavailable",
            Self::Secret(_) => "secret",
            Self::Platform(_) => "platform",
            Self::Cancelled => "cancelled",
        }
    }

    /// Whether the failure means the provider is currently unreachable/offline.
    pub fn is_offline(&self) -> bool {
        matches!(self, Self::ProviderConnection(_))
            || matches!(self, Self::Config(message) if message.contains("API key"))
    }

    pub fn retry_after(&self) -> Option<f64> {
        match self {
            Self::ProviderRateLimit { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    pub fn storage(message: impl Into<String>) -> Self {
        Self::Storage(message.into())
    }

    pub fn provider_response(message: impl Into<String>) -> Self {
        Self::ProviderResponse(message.into())
    }

    pub fn provider_connection(message: impl Into<String>) -> Self {
        Self::ProviderConnection(message.into())
    }

    pub fn voice(message: impl Into<String>) -> Self {
        Self::Voice(message.into())
    }
}
