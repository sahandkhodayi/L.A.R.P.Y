//! Voice configuration, consent gating and orchestrating service.

use std::sync::Arc;

use larpy_core::events::{EngineStatus, TranscriptResult};
use larpy_core::preferences::AppPreferences;
use larpy_core::LarpyError;

use crate::engines::{create_platform_recorder, PythonWhisperRecognizer, SystemSpeechSynthesizer};
use crate::types::{AudioRecorder, SpeechOptions, SpeechRecognizer, SpeechSynthesizer};

#[derive(Debug, Clone, PartialEq)]
pub struct VoiceConfig {
    pub enabled: bool,
    pub consent: bool,
    pub auto_speak: bool,
    pub muted: bool,
    pub rate: f32,
    pub voice: String,
    pub language: String,
    pub auto_send: bool,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            consent: false,
            auto_speak: false,
            muted: false,
            rate: 1.0,
            voice: String::new(),
            language: "en-US".into(),
            auto_send: true,
        }
    }
}

impl VoiceConfig {
    pub fn from_preferences(preferences: &AppPreferences) -> Self {
        Self {
            enabled: preferences.voice_enabled,
            consent: preferences.voice_consent,
            auto_speak: preferences.auto_speak,
            muted: preferences.tts_muted,
            rate: preferences.tts_rate as f32,
            voice: preferences.tts_voice.clone(),
            language: preferences.stt_language.clone(),
            auto_send: preferences.auto_send_voice,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VoiceStatus {
    pub recorder: EngineStatus,
    pub recognition: EngineStatus,
    pub synthesis: EngineStatus,
}

pub struct VoiceService {
    recorder: Arc<dyn AudioRecorder>,
    recognizer: Arc<dyn SpeechRecognizer>,
    synthesizer: Arc<dyn SpeechSynthesizer>,
    config: std::sync::RwLock<VoiceConfig>,
}

impl std::fmt::Debug for VoiceService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceService")
            .field("status", &self.status())
            .finish()
    }
}

impl VoiceService {
    pub fn new(
        recorder: Arc<dyn AudioRecorder>,
        recognizer: Arc<dyn SpeechRecognizer>,
        synthesizer: Arc<dyn SpeechSynthesizer>,
        config: VoiceConfig,
    ) -> Self {
        Self {
            recorder,
            recognizer,
            synthesizer,
            config: std::sync::RwLock::new(config),
        }
    }

    pub fn default_engines() -> Self {
        Self::new(
            create_platform_recorder(),
            Arc::new(PythonWhisperRecognizer::new()),
            Arc::new(SystemSpeechSynthesizer::new()),
            VoiceConfig::default(),
        )
    }

    pub fn status(&self) -> VoiceStatus {
        VoiceStatus {
            recorder: self.recorder.status(),
            recognition: self.recognizer.status(),
            synthesis: self.synthesizer.status(),
        }
    }

    pub fn configure_from_preferences(&self, preferences: &AppPreferences) {
        if let Ok(mut config) = self.config.write() {
            *config = VoiceConfig::from_preferences(preferences);
        }
    }

    pub fn config(&self) -> VoiceConfig {
        self.config
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Explicit push-to-talk start. Requires enabled voice input and consent.
    pub async fn begin_listening(&self) -> Result<(), LarpyError> {
        let config = self.config();
        if !config.enabled {
            return Err(LarpyError::Voice(
                "Voice input is disabled in Settings.".into(),
            ));
        }
        if !config.consent {
            return Err(LarpyError::Voice(
                "Microphone consent is required before recording. Review and allow voice input first."
                    .into(),
            ));
        }
        let recorder_status = self.recorder.status();
        if !recorder_status.available {
            return Err(LarpyError::VoiceUnavailable(
                recorder_status
                    .reason
                    .unwrap_or_else(|| "Microphone recording is unavailable.".into()),
            ));
        }
        let recognition_status = self.recognizer.status();
        if !recognition_status.available {
            return Err(LarpyError::VoiceUnavailable(
                recognition_status
                    .reason
                    .unwrap_or_else(|| "Speech recognition is unavailable.".into()),
            ));
        }
        self.recorder.start().await
    }

    /// Push-to-talk release: stop recording and transcribe locally.
    pub async fn end_listening(&self) -> Result<TranscriptResult, LarpyError> {
        let audio = self.recorder.stop().await?;
        let recognition_status = self.recognizer.status();
        if !recognition_status.available {
            return Err(LarpyError::VoiceUnavailable(
                recognition_status
                    .reason
                    .unwrap_or_else(|| "Speech recognition is unavailable.".into()),
            ));
        }
        let config = self.config();
        let language = crate::engines::language_to_whisper_code(Some(&config.language));
        let result = self
            .recognizer
            .transcribe(audio, language.as_deref())
            .await?;
        let text = result.text.trim().to_string();
        if text.is_empty() {
            return Err(LarpyError::Voice("No speech was recognized.".into()));
        }
        Ok(TranscriptResult { text, ..result })
    }

    pub async fn cancel_listening(&self) -> Result<(), LarpyError> {
        self.recorder.cancel().await
    }

    pub fn should_auto_send_voice(&self) -> bool {
        self.config().auto_send
    }

    pub fn should_auto_speak(&self) -> bool {
        let config = self.config();
        config.enabled && !config.muted && config.auto_speak
    }

    /// Speak an assistant reply with the configured local synthesis engine.
    pub async fn speak_reply(&self, text: &str) -> Result<(), LarpyError> {
        let status = self.synthesizer.status();
        if !status.available {
            return Err(LarpyError::VoiceUnavailable(
                status
                    .reason
                    .unwrap_or_else(|| "Text-to-speech is unavailable.".into()),
            ));
        }
        let config = self.config();
        let options = SpeechOptions {
            language: config.language,
            rate: config.rate,
            voice: config.voice,
        };
        self.synthesizer.speak(text, &options).await
    }

    /// Stop speaking immediately (idempotent).
    pub async fn stop_speaking(&self) -> Result<(), LarpyError> {
        self.synthesizer.stop().await
    }

    pub fn is_speaking(&self) -> bool {
        self.synthesizer.is_speaking()
    }
}

pub fn create_default_voice_service() -> VoiceService {
    VoiceService::default_engines()
}
