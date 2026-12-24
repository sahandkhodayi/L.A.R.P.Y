//! Voice adapter traits and shared value types.

use async_trait::async_trait;

use larpy_core::events::{EngineStatus, TranscriptResult};
use larpy_core::LarpyError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedAudio {
    pub bytes: Vec<u8>,
    pub mime_type: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeechOptions {
    pub language: String,
    pub rate: f32,
    pub voice: String,
}

impl Default for SpeechOptions {
    fn default() -> Self {
        Self {
            language: "en-US".into(),
            rate: 1.0,
            voice: String::new(),
        }
    }
}

#[async_trait]
pub trait AudioRecorder: Send + Sync {
    fn status(&self) -> EngineStatus;
    async fn start(&self) -> Result<(), LarpyError>;
    async fn stop(&self) -> Result<RecordedAudio, LarpyError>;
    async fn cancel(&self) -> Result<(), LarpyError>;
}

#[async_trait]
pub trait SpeechRecognizer: Send + Sync {
    fn status(&self) -> EngineStatus;
    async fn transcribe(
        &self,
        audio: RecordedAudio,
        language: Option<&str>,
    ) -> Result<TranscriptResult, LarpyError>;
}

#[async_trait]
pub trait SpeechSynthesizer: Send + Sync {
    fn status(&self) -> EngineStatus;
    async fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), LarpyError>;
    async fn stop(&self) -> Result<(), LarpyError>;
    fn is_speaking(&self) -> bool;
}
