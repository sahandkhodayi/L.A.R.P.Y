//! Replaceable voice subsystem: push-to-talk capture, speech-to-text, text-to-speech.
//!
//! Speech engines are separate adapters. TokenRouter's configured model route
//! is text-only: only the recognized transcript is sent through the chat
//! provider, never raw audio.

pub mod engines;
pub mod service;
pub mod types;

pub use engines::{
    create_platform_recorder, language_to_whisper_code, PythonWhisperRecognizer,
    SystemSpeechSynthesizer,
};
pub use service::{create_default_voice_service, VoiceConfig, VoiceService, VoiceStatus};
pub use types::{
    AudioRecorder, RecordedAudio, SpeechOptions, SpeechRecognizer, SpeechSynthesizer,
};
