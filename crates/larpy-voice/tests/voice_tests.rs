use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use async_trait::async_trait;
use larpy_core::events::{EngineStatus, TranscriptResult};
use larpy_core::preferences::AppPreferences;
use larpy_core::LarpyError;
use larpy_voice::engines::{
    language_to_whisper_code, PythonWhisperRecognizer, SystemSpeechSynthesizer,
};
use larpy_voice::{
    AudioRecorder, RecordedAudio, SpeechOptions, SpeechRecognizer, SpeechSynthesizer, VoiceConfig,
    VoiceService,
};

#[derive(Default)]
struct CallLog {
    started: AtomicUsize,
    stopped: AtomicUsize,
    cancelled: AtomicUsize,
    transcribe_language: Mutex<Option<Option<String>>>,
    spoken: Mutex<Vec<(String, SpeechOptions)>>,
    synth_stopped: AtomicUsize,
}

struct MockRecorder {
    available: bool,
    log: std::sync::Arc<CallLog>,
    active: AtomicBool,
}

#[async_trait]
impl AudioRecorder for MockRecorder {
    fn status(&self) -> EngineStatus {
        EngineStatus {
            available: self.available,
            engine: Some("mock recorder".into()),
            model: None,
            local: true,
            reason: (!self.available).then(|| "no microphone in test".to_string()),
            install_hint: None,
        }
    }

    async fn start(&self) -> Result<(), LarpyError> {
        if !self.available {
            return Err(LarpyError::VoiceUnavailable("no microphone in test".into()));
        }
        self.log.started.fetch_add(1, Ordering::SeqCst);
        self.active.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn stop(&self) -> Result<RecordedAudio, LarpyError> {
        if !self.active.swap(false, Ordering::SeqCst) {
            return Err(LarpyError::Voice("not recording".into()));
        }
        self.log.stopped.fetch_add(1, Ordering::SeqCst);
        Ok(RecordedAudio {
            bytes: vec![1, 2, 3, 4, 5],
            mime_type: "audio/wav".into(),
            duration_ms: 500,
        })
    }

    async fn cancel(&self) -> Result<(), LarpyError> {
        self.log.cancelled.fetch_add(1, Ordering::SeqCst);
        self.active.store(false, Ordering::SeqCst);
        Ok(())
    }
}

struct MockRecognizer {
    available: bool,
    log: std::sync::Arc<CallLog>,
    text: String,
}

#[async_trait]
impl SpeechRecognizer for MockRecognizer {
    fn status(&self) -> EngineStatus {
        EngineStatus {
            available: self.available,
            engine: Some("mock stt".into()),
            model: Some("base".into()),
            local: true,
            reason: (!self.available).then(|| "stt unavailable".to_string()),
            install_hint: None,
        }
    }

    async fn transcribe(
        &self,
        _audio: RecordedAudio,
        language: Option<&str>,
    ) -> Result<TranscriptResult, LarpyError> {
        *self.log.transcribe_language.lock().unwrap() = Some(language.map(str::to_string));
        Ok(TranscriptResult {
            text: format!("  {}  ", self.text),
            engine: "mock stt".into(),
            model: Some("base".into()),
            local: true,
            language: language.map(str::to_string),
        })
    }
}

struct MockSynthesizer {
    available: bool,
    log: std::sync::Arc<CallLog>,
    speaking: AtomicBool,
}

#[async_trait]
impl SpeechSynthesizer for MockSynthesizer {
    fn status(&self) -> EngineStatus {
        EngineStatus {
            available: self.available,
            engine: Some("mock tts".into()),
            model: None,
            local: true,
            reason: (!self.available).then(|| "tts unavailable".to_string()),
            install_hint: None,
        }
    }

    async fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), LarpyError> {
        self.log
            .spoken
            .lock()
            .unwrap()
            .push((text.to_string(), options.clone()));
        self.speaking.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn stop(&self) -> Result<(), LarpyError> {
        self.log.synth_stopped.fetch_add(1, Ordering::SeqCst);
        self.speaking.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn is_speaking(&self) -> bool {
        self.speaking.load(Ordering::SeqCst)
    }
}

fn build(
    recorder_available: bool,
    recognizer_available: bool,
    synth_available: bool,
    text: &str,
    config: VoiceConfig,
) -> (VoiceService, std::sync::Arc<CallLog>) {
    let log = std::sync::Arc::new(CallLog::default());
    let service = VoiceService::new(
        std::sync::Arc::new(MockRecorder {
            available: recorder_available,
            log: std::sync::Arc::clone(&log),
            active: AtomicBool::new(false),
        }),
        std::sync::Arc::new(MockRecognizer {
            available: recognizer_available,
            log: std::sync::Arc::clone(&log),
            text: text.to_string(),
        }),
        std::sync::Arc::new(MockSynthesizer {
            available: synth_available,
            log: std::sync::Arc::clone(&log),
            speaking: AtomicBool::new(false),
        }),
        config,
    );
    (service, log)
}

#[tokio::test]
async fn push_to_talk_requires_enabled_voice_and_explicit_consent() {
    let (service, log) = build(true, true, true, "hello", VoiceConfig::default());
    let error = service.begin_listening().await.unwrap_err();
    assert!(error.to_string().contains("consent"));
    assert_eq!(log.started.load(Ordering::SeqCst), 0);

    let disabled = VoiceConfig {
        enabled: false,
        consent: true,
        ..VoiceConfig::default()
    };
    let (service, log) = build(true, true, true, "hello", disabled);
    let error = service.begin_listening().await.unwrap_err();
    assert!(error.to_string().contains("disabled"));
    assert_eq!(log.started.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn push_to_talk_flow_transcribes_with_configured_language() {
    let config = VoiceConfig {
        consent: true,
        language: "fa-IR".into(),
        ..VoiceConfig::default()
    };
    let (service, log) = build(true, true, true, "سلام دنیا", config);
    service.begin_listening().await.unwrap();
    assert_eq!(log.started.load(Ordering::SeqCst), 1);
    let result = service.end_listening().await.unwrap();
    assert_eq!(result.text, "سلام دنیا");
    assert_eq!(log.stopped.load(Ordering::SeqCst), 1);
    assert_eq!(
        log.transcribe_language.lock().unwrap().clone().unwrap(),
        Some("fa".to_string())
    );
    assert!(result.local);
    assert_eq!(result.engine, "mock stt");
}

#[tokio::test]
async fn unavailable_engines_fail_with_clear_errors_before_recording() {
    let config = VoiceConfig {
        consent: true,
        ..VoiceConfig::default()
    };
    let (service, log) = build(false, false, false, "x", config.clone());
    let error = service.begin_listening().await.unwrap_err();
    assert!(matches!(error, LarpyError::VoiceUnavailable(_)));
    assert!(error.to_string().contains("no microphone"));
    service.cancel_listening().await.unwrap();
    assert_eq!(log.cancelled.load(Ordering::SeqCst), 1);

    let (service, log) = build(true, false, false, "x", config.clone());
    let error = service.begin_listening().await.unwrap_err();
    assert!(matches!(error, LarpyError::VoiceUnavailable(_)));
    assert!(error.to_string().contains("stt unavailable"));
    assert_eq!(log.started.load(Ordering::SeqCst), 0);
    assert_eq!(log.stopped.load(Ordering::SeqCst), 0);

    let error = service.speak_reply("hello").await.unwrap_err();
    assert!(matches!(error, LarpyError::VoiceUnavailable(_)));
}

#[tokio::test]
async fn speaking_uses_voice_options_and_stops_immediately() {
    let config = VoiceConfig {
        consent: true,
        auto_speak: true,
        rate: 1.25,
        voice: "Ada".into(),
        language: "fa-IR".into(),
        ..VoiceConfig::default()
    };
    let (service, log) = build(true, true, true, "x", config);
    service.speak_reply("Hello from L.A.R.P.Y.").await.unwrap();
    assert!(service.is_speaking());
    {
        let spoken = log.spoken.lock().unwrap();
        assert_eq!(spoken.len(), 1);
        assert_eq!(spoken[0].0, "Hello from L.A.R.P.Y.");
        assert_eq!(spoken[0].1.rate, 1.25);
        assert_eq!(spoken[0].1.voice, "Ada");
        assert_eq!(spoken[0].1.language, "fa-IR");
    }
    service.stop_speaking().await.unwrap();
    assert!(!service.is_speaking());
    assert_eq!(log.synth_stopped.load(Ordering::SeqCst), 1);
    // Stop is idempotent.
    service.stop_speaking().await.unwrap();
    assert_eq!(log.synth_stopped.load(Ordering::SeqCst), 2);
}

#[test]
fn configuration_maps_from_preferences() {
    let preferences = AppPreferences {
        voice_enabled: true,
        voice_consent: true,
        auto_speak: true,
        tts_muted: false,
        tts_rate: 1.5,
        tts_voice: "Voice".into(),
        stt_language: "en-US".into(),
        auto_send_voice: false,
        ..AppPreferences::default()
    };
    let config = VoiceConfig::from_preferences(&preferences);
    assert!(config.enabled && config.consent && config.auto_speak);
    assert_eq!(config.rate, 1.5);
    assert_eq!(config.voice, "Voice");
    assert!(!config.auto_send);
    assert!(!VoiceConfig::from_preferences(&AppPreferences::default()).consent);
}

#[test]
fn language_mapping_covers_english_persian_and_auto() {
    assert_eq!(
        language_to_whisper_code(Some("en-US")).as_deref(),
        Some("en")
    );
    assert_eq!(
        language_to_whisper_code(Some("fa-IR")).as_deref(),
        Some("fa")
    );
    assert_eq!(language_to_whisper_code(Some("en")).as_deref(), Some("en"));
    assert_eq!(language_to_whisper_code(Some("auto")), None);
}

#[test]
fn optional_and_system_voice_engines_report_unavailability_honestly() {
    let recognizer =
        PythonWhisperRecognizer::new().with_python("/definitely/not/a/python/interpreter");
    let status = recognizer.status();
    assert!(!status.available);
    assert!(status.local);
    assert!(status
        .reason
        .unwrap_or_default()
        .contains("No Python interpreter"));

    let synth = SystemSpeechSynthesizer::with_path(std::ffi::OsString::new());
    let status = synth.status();
    assert!(!status.available);
    assert!(status
        .reason
        .unwrap_or_default()
        .contains("No local text-to-speech"));

    let recorder = larpy_voice::engines::create_platform_recorder();
    let status = recorder.status();
    assert!(status.local);
    if !status.available {
        assert!(status.reason.is_some());
        assert!(status.install_hint.is_some());
    }
}

#[tokio::test]
async fn whisper_worker_with_missing_python_is_unavailable() {
    let recognizer =
        PythonWhisperRecognizer::new().with_python("/definitely/not/a/python/interpreter");
    let error = recognizer
        .transcribe(
            RecordedAudio {
                bytes: b"RIFFfake-wav-data".to_vec(),
                mime_type: "audio/wav".into(),
                duration_ms: 100,
            },
            Some("en"),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, LarpyError::VoiceUnavailable(_)),
        "{error:?}"
    );
}
