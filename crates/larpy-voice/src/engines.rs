//! Platform and optional-worker implementations of the voice adapters.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::Notify;
use uuid::Uuid;

use larpy_core::events::{EngineStatus, TranscriptResult};
use larpy_core::LarpyError;

use crate::types::{
    AudioRecorder, RecordedAudio, SpeechOptions, SpeechRecognizer, SpeechSynthesizer,
};

const VOICE_INSTALL_HINT: &str = "pip install -e \".[voice]\" (faster-whisper CPU-only)";
#[cfg(not(target_os = "windows"))]
const TTS_INSTALL_HINT_LINUX: &str =
    "Install a local speech engine such as espeak-ng or speech-dispatcher (spd-say).";

pub fn language_to_whisper_code(language: Option<&str>) -> Option<String> {
    let raw = language?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("auto") {
        return None;
    }
    let primary = raw
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if (2..=3).contains(&primary.len()) && primary.chars().all(|ch| ch.is_ascii_alphabetic()) {
        Some(primary)
    } else {
        None
    }
}

fn find_in_path(tool: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let extensions: Vec<String> = if cfg!(target_os = "windows") {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    for directory in std::env::split_paths(path) {
        for extension in &extensions {
            let candidate = if extension.is_empty()
                || tool
                    .to_ascii_lowercase()
                    .ends_with(&extension.to_ascii_lowercase())
            {
                directory.join(tool)
            } else {
                directory.join(format!("{tool}{extension}"))
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn current_path() -> OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Speech recognition: optional local faster-whisper CPU worker
// ---------------------------------------------------------------------------

const STT_WORKER_SCRIPT: &str = r#"
import json, sys
audio_path, output_path, language, model_name = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
def write(payload):
    with open(output_path, "w", encoding="utf-8") as handle:
        json.dump(payload, handle, ensure_ascii=False)
try:
    from faster_whisper import WhisperModel
except Exception:
    write({"error": "unavailable", "message": "Local speech recognition (faster-whisper) is not installed. Install the optional local speech extra."})
    sys.exit(3)
try:
    model = WhisperModel(model_name, device="cpu", compute_type="int8")
    segments, info = model.transcribe(audio_path, language=(language or None), vad_filter=True)
    text = "".join(str(getattr(segment, "text", "")) for segment in segments).strip()
    detected = getattr(info, "language", None) or language or None
    write({"text": text, "engine": "faster-whisper (local CPU)", "model": model_name, "language": detected})
except Exception as exc:
    write({"error": "transcription_failed", "message": type(exc).__name__ + ": " + str(exc)[:300]})
    sys.exit(4)
"#;

const STT_CHECK_SCRIPT: &str = r#"
import importlib.util, json
spec = importlib.util.find_spec("faster_whisper")
print(json.dumps({"available": spec is not None}))
"#;

const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;

pub struct PythonWhisperRecognizer {
    python: Option<PathBuf>,
    model: String,
    timeout: Duration,
}

impl std::fmt::Debug for PythonWhisperRecognizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PythonWhisperRecognizer")
            .field("python", &self.python)
            .field("model", &self.model)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl Default for PythonWhisperRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

impl PythonWhisperRecognizer {
    pub fn new() -> Self {
        let python = std::env::var_os("LARPY_PYTHON")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let model = std::env::var("LARPY_WHISPER_MODEL")
            .ok()
            .map(|m| m.trim().to_string())
            .filter(|m| {
                !m.is_empty()
                    && m.len() <= 120
                    && m.chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || "._/-".contains(ch))
            })
            .unwrap_or_else(|| "base".into());
        let timeout = std::env::var("LARPY_STT_TIMEOUT")
            .ok()
            .and_then(|raw| raw.parse::<f64>().ok())
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .map(Duration::from_secs_f64)
            .unwrap_or(Duration::from_secs(300));
        Self {
            python,
            model,
            timeout,
        }
    }

    pub fn with_python(mut self, python: impl Into<PathBuf>) -> Self {
        self.python = Some(python.into());
        self
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = model.into();
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn python_candidates(&self) -> Vec<PathBuf> {
        if let Some(explicit) = &self.python {
            return vec![explicit.clone()];
        }
        if cfg!(target_os = "windows") {
            vec![PathBuf::from("python")]
        } else {
            vec![PathBuf::from("python3"), PathBuf::from("python")]
        }
    }

    fn check_interpreter(&self, python: &Path) -> Result<bool, String> {
        let mut child = std::process::Command::new(python)
            .args(["-c", STT_CHECK_SCRIPT])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| error.to_string())?;
        let started = std::time::Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if started.elapsed() > Duration::from_secs(5) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("availability check timed out".into());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err("availability check failed".into());
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let Some(line) = text
            .lines()
            .rev()
            .find(|line| line.trim_start().starts_with('{'))
        else {
            return Err("availability check returned no JSON".into());
        };
        let payload: Value =
            serde_json::from_str(line.trim()).map_err(|_| "invalid JSON".to_string())?;
        Ok(payload
            .get("available")
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }
}

#[async_trait]
impl SpeechRecognizer for PythonWhisperRecognizer {
    fn status(&self) -> EngineStatus {
        let candidates = self.python_candidates();
        let mut last_error = None;
        for python in &candidates {
            match self.check_interpreter(python) {
                Ok(true) => {
                    return EngineStatus {
                        available: true,
                        engine: Some("faster-whisper (local CPU)".into()),
                        model: Some(self.model.clone()),
                        local: true,
                        reason: None,
                        install_hint: None,
                    }
                }
                Ok(false) => {
                    return EngineStatus {
                        available: false,
                        engine: None,
                        model: Some(self.model.clone()),
                        local: true,
                        reason: Some(format!(
                            "Optional local speech recognition (faster-whisper) is not installed for interpreter {}. Audio stays on this device once installed.",
                            python.display()
                        )),
                        install_hint: Some(VOICE_INSTALL_HINT.into()),
                    }
                }
                Err(error) => last_error = Some(format!("{}: {error}", python.display())),
            }
        }
        EngineStatus {
            available: false,
            engine: None,
            model: Some(self.model.clone()),
            local: true,
            reason: Some(format!(
                "No Python interpreter was found for the optional faster-whisper speech worker ({}).",
                last_error.unwrap_or_else(|| "no interpreter configured".into())
            )),
            install_hint: Some(VOICE_INSTALL_HINT.into()),
        }
    }

    async fn transcribe(
        &self,
        audio: RecordedAudio,
        language: Option<&str>,
    ) -> Result<TranscriptResult, LarpyError> {
        if audio.bytes.is_empty() || audio.bytes.len() > MAX_AUDIO_BYTES {
            return Err(LarpyError::Voice(
                "The audio recording is empty or too large.".into(),
            ));
        }
        let extension = match audio.mime_type.as_str() {
            "audio/wav" | "audio/x-wav" => "wav",
            "audio/webm" => "webm",
            "audio/ogg" => "ogg",
            "audio/mp4" => "m4a",
            "audio/mpeg" => "mp3",
            _ => {
                return Err(LarpyError::Voice(
                    "Unsupported audio recording format.".into(),
                ))
            }
        };
        let base = Uuid::new_v4().simple().to_string();
        let audio_path = std::env::temp_dir().join(format!("larpy-stt-{base}.{extension}"));
        let output_path = std::env::temp_dir().join(format!("larpy-stt-{base}.json"));
        tokio::fs::write(&audio_path, &audio.bytes)
            .await
            .map_err(|error| LarpyError::Voice(format!("Could not prepare audio: {error}")))?;
        let language_code = language_to_whisper_code(language).unwrap_or_default();
        let mut last_spawn_error = None;
        for python in self.python_candidates() {
            let mut command = tokio::process::Command::new(&python);
            command
                .arg("-c")
                .arg(STT_WORKER_SCRIPT)
                .arg(&audio_path)
                .arg(&output_path)
                .arg(&language_code)
                .arg(&self.model)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    last_spawn_error = Some(format!("{}: {error}", python.display()));
                    continue;
                }
            };
            let output = match tokio::time::timeout(self.timeout, child.wait_with_output()).await {
                Err(_) => {
                    let _ = tokio::fs::remove_file(&audio_path).await;
                    let _ = tokio::fs::remove_file(&output_path).await;
                    return Err(LarpyError::Voice(format!(
                        "Speech recognition timed out after {} seconds.",
                        self.timeout.as_secs_f64()
                    )));
                }
                Ok(Err(error)) => {
                    let _ = tokio::fs::remove_file(&audio_path).await;
                    let _ = tokio::fs::remove_file(&output_path).await;
                    return Err(LarpyError::Voice(format!(
                        "Speech recognition worker failed ({error})."
                    )));
                }
                Ok(Ok(output)) => output,
            };
            let payload = match tokio::fs::read_to_string(&output_path).await {
                Ok(raw) => serde_json::from_str::<Value>(&raw).ok(),
                Err(_) => None,
            };
            let _ = tokio::fs::remove_file(&audio_path).await;
            let _ = tokio::fs::remove_file(&output_path).await;
            if let Some(payload) = payload {
                if let Some(error_kind) = payload.get("error").and_then(Value::as_str) {
                    let message = payload
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Local speech recognition failed.")
                        .to_string();
                    if error_kind == "unavailable" {
                        return Err(LarpyError::VoiceUnavailable(message));
                    }
                    return Err(LarpyError::Voice(message));
                }
                let text = payload
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if text.is_empty() {
                    return Err(LarpyError::Voice("No speech was recognized.".into()));
                }
                return Ok(TranscriptResult {
                    text,
                    engine: payload
                        .get("engine")
                        .and_then(Value::as_str)
                        .unwrap_or("faster-whisper (local CPU)")
                        .to_string(),
                    model: Some(
                        payload
                            .get("model")
                            .and_then(Value::as_str)
                            .unwrap_or(&self.model)
                            .to_string(),
                    ),
                    local: true,
                    language: payload
                        .get("language")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                });
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail: String = stderr
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(200)
                .collect();
            if output.status.success() {
                return Err(LarpyError::Voice(
                    "Local speech recognition returned an unexpected empty result.".into(),
                ));
            }
            return Err(LarpyError::Voice(format!(
                "Local speech recognition failed (exit code {}).{}",
                output.status.code().unwrap_or(-1),
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(" {detail}")
                }
            )));
        }
        let _ = tokio::fs::remove_file(&audio_path).await;
        let _ = tokio::fs::remove_file(&output_path).await;
        Err(LarpyError::VoiceUnavailable(format!(
            "No Python interpreter was found for the optional faster-whisper speech worker ({}).",
            last_spawn_error.unwrap_or_else(|| "python3/python not on PATH".into())
        )))
    }
}

// ---------------------------------------------------------------------------
// Text-to-speech: Windows System.Speech or Linux espeak-ng / espeak / spd-say
// ---------------------------------------------------------------------------

struct SynthEngine {
    name: String,
    executable: PathBuf,
    kind: SynthKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum SynthKind {
    WindowsSapi,
    Espeak,
    SpdSay,
}

pub struct SystemSpeechSynthesizer {
    engine: Option<SynthEngine>,
    unavailable_reason: Option<String>,
    install_hint: Option<String>,
    speaking: AtomicBool,
    stop_requested: AtomicBool,
    stop_notify: Notify,
}

impl std::fmt::Debug for SystemSpeechSynthesizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemSpeechSynthesizer")
            .field("engine", &self.engine.as_ref().map(|e| &e.name))
            .field("available", &self.engine.is_some())
            .finish()
    }
}

impl Default for SystemSpeechSynthesizer {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemSpeechSynthesizer {
    pub fn new() -> Self {
        Self::with_path(current_path())
    }

    pub fn with_path(path: OsString) -> Self {
        let mut unavailable_reason = None;
        let mut install_hint = None;
        let engine = Self::detect_engine(&path, &mut unavailable_reason, &mut install_hint);
        Self {
            engine,
            unavailable_reason,
            install_hint,
            speaking: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            stop_notify: Notify::new(),
        }
    }

    fn detect_engine(
        path: &std::ffi::OsStr,
        reason: &mut Option<String>,
        hint: &mut Option<String>,
    ) -> Option<SynthEngine> {
        #[cfg(target_os = "windows")]
        {
            let _ = path;
            for name in ["powershell", "powershell.exe", "pwsh"] {
                if let Some(executable) = find_in_path(name, path) {
                    return Some(SynthEngine {
                        name: "Windows SAPI (System.Speech)".into(),
                        executable,
                        kind: SynthKind::WindowsSapi,
                    });
                }
            }
            *reason = Some(
                "Windows PowerShell / System.Speech was not found. Text-to-speech is unavailable."
                    .into(),
            );
            *hint = None;
            None
        }
        #[cfg(not(target_os = "windows"))]
        {
            for (tool, kind) in [
                ("espeak-ng", SynthKind::Espeak),
                ("espeak", SynthKind::Espeak),
                ("spd-say", SynthKind::SpdSay),
            ] {
                if let Some(executable) = find_in_path(tool, path) {
                    return Some(SynthEngine {
                        name: format!("{tool} (local)"),
                        executable,
                        kind,
                    });
                }
            }
            *reason = Some(
                "No local text-to-speech engine was found (tried espeak-ng, espeak, spd-say)."
                    .into(),
            );
            *hint = Some(TTS_INSTALL_HINT_LINUX.into());
            None
        }
    }

    fn build_command(
        &self,
        engine: &SynthEngine,
        text_file: &Path,
        options: &SpeechOptions,
    ) -> Result<tokio::process::Command, LarpyError> {
        let rate = if options.rate.is_finite() {
            options.rate.clamp(0.5, 2.0)
        } else {
            1.0
        };
        match engine.kind {
            SynthKind::WindowsSapi => {
                let path_escaped = text_file.to_string_lossy().replace('\'', "''");
                let voice = options.voice.trim().replace('\'', "''");
                let rate_i = (((rate - 1.0) * 10.0).round() as i32).clamp(-10, 10);
                let language = options.language.trim();
                let mut voice_script = String::new();
                if !voice.is_empty() {
                    voice_script
                        .push_str(&format!("try {{ $s.SelectVoice('{voice}') }} catch {{}}; "));
                } else if language.to_ascii_lowercase().starts_with("fa") {
                    voice_script.push_str(
                        "try { $s.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::NotSet, [System.Speech.Synthesis.VoiceAge]::NotSet, 0, [System.Globalization.CultureInfo]::GetCultureInfo('fa-IR')) } catch {}; ",
                    );
                }
                let script = format!(
                    "Add-Type -AssemblyName System.Speech; $text = [System.IO.File]::ReadAllText('{path_escaped}'); $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Rate = {rate_i}; {voice_script}$s.Speak($text); $s.Dispose()"
                );
                let mut command = tokio::process::Command::new(&engine.executable);
                command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
                Ok(command)
            }
            SynthKind::Espeak => {
                let speed = ((175.0 * rate).round() as i64).clamp(80, 450);
                let mut voice = if options.voice.trim().is_empty() {
                    language_to_whisper_code(Some(&options.language)).unwrap_or_else(|| "en".into())
                } else {
                    options.voice.trim().to_string()
                };
                if voice.eq_ignore_ascii_case("en") {
                    voice = "en-us".into();
                } else if voice.eq_ignore_ascii_case("fa") {
                    voice = "fa".into();
                }
                let mut command = tokio::process::Command::new(&engine.executable);
                command
                    .arg("-s")
                    .arg(speed.to_string())
                    .arg("-v")
                    .arg(voice)
                    .arg("-f")
                    .arg(text_file);
                Ok(command)
            }
            SynthKind::SpdSay => {
                let language = language_to_whisper_code(Some(&options.language))
                    .unwrap_or_else(|| "en".into());
                let rate_offset = (((rate - 1.0) * 50.0).round() as i32).clamp(-50, 50);
                let mut command = tokio::process::Command::new(&engine.executable);
                command
                    .arg("-l")
                    .arg(language)
                    .arg("-r")
                    .arg(rate_offset.to_string())
                    .arg("-w");
                Ok(command)
            }
        }
    }

    pub fn engine_name(&self) -> Option<&str> {
        self.engine.as_ref().map(|engine| engine.name.as_str())
    }
}

struct SpeakingGuard<'a>(&'a AtomicBool);

impl Drop for SpeakingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[async_trait]
impl SpeechSynthesizer for SystemSpeechSynthesizer {
    fn status(&self) -> EngineStatus {
        match &self.engine {
            Some(engine) => EngineStatus {
                available: true,
                engine: Some(engine.name.clone()),
                model: None,
                local: true,
                reason: None,
                install_hint: None,
            },
            None => EngineStatus {
                available: false,
                engine: None,
                model: None,
                local: true,
                reason: self.unavailable_reason.clone(),
                install_hint: self.install_hint.clone(),
            },
        }
    }

    async fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), LarpyError> {
        let Some(engine) = &self.engine else {
            return Err(LarpyError::VoiceUnavailable(
                self.unavailable_reason
                    .clone()
                    .unwrap_or_else(|| "Text-to-speech is unavailable.".into()),
            ));
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        if self.speaking.swap(true, Ordering::SeqCst) {
            return Err(LarpyError::Voice("Speech is already in progress.".into()));
        }
        let _guard = SpeakingGuard(&self.speaking);
        self.stop_requested.store(false, Ordering::SeqCst);

        let text_path =
            std::env::temp_dir().join(format!("larpy-tts-{}.txt", Uuid::new_v4().simple()));
        tokio::fs::write(&text_path, trimmed)
            .await
            .map_err(|error| {
                LarpyError::Voice(format!("Could not prepare speech text: {error}"))
            })?;
        let mut command = self.build_command(engine, &text_path, options)?;
        let mut command = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if engine.kind == SynthKind::SpdSay {
            command = command.arg(format!(" {trimmed}"));
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = tokio::fs::remove_file(&text_path).await;
                return Err(LarpyError::Voice(format!(
                    "Could not start text-to-speech: {error}"
                )));
            }
        };
        if self.stop_requested.load(Ordering::SeqCst) {
            let _ = child.start_kill();
            let _ = child.wait().await;
            let _ = tokio::fs::remove_file(&text_path).await;
            return Err(LarpyError::Cancelled);
        }
        let notified = self.stop_notify.notified();
        tokio::pin!(notified);
        let status = tokio::select! {
            result = child.wait() => result,
            _ = &mut notified => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                let _ = tokio::fs::remove_file(&text_path).await;
                return Err(LarpyError::Cancelled);
            }
        };
        let stderr = if let Some(mut pipe) = child.stderr.take() {
            let mut buffer = Vec::new();
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut pipe, &mut buffer).await;
            String::from_utf8_lossy(&buffer).to_string()
        } else {
            String::new()
        };
        let _ = tokio::fs::remove_file(&text_path).await;
        match status {
            Ok(exit) if exit.success() => Ok(()),
            Ok(exit) => {
                let detail: String = stderr
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(200)
                    .collect();
                Err(LarpyError::Voice(format!(
                    "Text-to-speech failed (exit code {}).{}",
                    exit.code().unwrap_or(-1),
                    if detail.is_empty() {
                        String::new()
                    } else {
                        format!(" {detail}")
                    }
                )))
            }
            Err(error) => Err(LarpyError::Voice(format!(
                "Text-to-speech process failed: {error}"
            ))),
        }
    }

    async fn stop(&self) -> Result<(), LarpyError> {
        self.stop_requested.store(true, Ordering::SeqCst);
        self.stop_notify.notify_waiters();
        self.stop_notify.notify_one();
        Ok(())
    }

    fn is_speaking(&self) -> bool {
        self.speaking.load(Ordering::SeqCst)
    }
}

// ---------------------------------------------------------------------------
// Microphone recorder: Linux CLI capture or Windows native WASAPI (cpal)
// ---------------------------------------------------------------------------

pub fn create_platform_recorder() -> Arc<dyn AudioRecorder> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(windows_recorder::CpalRecorder::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Arc::new(CommandRecorder::new())
    }
}

#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecorderTool {
    Parecord,
    Arecord,
    Ffmpeg,
}

#[cfg(not(target_os = "windows"))]
struct ActiveRecording {
    child: tokio::process::Child,
    path: PathBuf,
    started: std::time::Instant,
}

#[cfg(not(target_os = "windows"))]
pub struct CommandRecorder {
    tool: Option<(RecorderTool, PathBuf)>,
    unavailable_reason: Option<String>,
    active: tokio::sync::Mutex<Option<ActiveRecording>>,
}

#[cfg(not(target_os = "windows"))]
impl Default for CommandRecorder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(target_os = "windows"))]
impl CommandRecorder {
    pub fn new() -> Self {
        Self::with_path(current_path())
    }

    pub fn with_path(path: OsString) -> Self {
        for (name, tool) in [
            ("parecord", RecorderTool::Parecord),
            ("arecord", RecorderTool::Arecord),
            ("ffmpeg", RecorderTool::Ffmpeg),
        ] {
            if let Some(executable) = find_in_path(name, &path) {
                return Self {
                    tool: Some((tool, executable)),
                    unavailable_reason: None,
                    active: tokio::sync::Mutex::new(None),
                };
            }
        }
        Self {
            tool: None,
            unavailable_reason: Some(
                "No supported microphone recorder was found (tried parecord, arecord, ffmpeg). Install pulseaudio-utils, alsa-utils, or ffmpeg to enable push-to-talk recording on Linux/WSLg."
                    .into(),
            ),
            active: tokio::sync::Mutex::new(None),
        }
    }

    fn output_path() -> PathBuf {
        std::env::temp_dir().join(format!("larpy-voice-{}.wav", Uuid::new_v4().simple()))
    }

    fn build_command(
        tool: RecorderTool,
        executable: &Path,
        output: &Path,
    ) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(executable);
        match tool {
            RecorderTool::Parecord => {
                command
                    .arg("--channels=1")
                    .arg("--rate=16000")
                    .arg("--format=s16le")
                    .arg("--file-format=wav")
                    .arg(output);
            }
            RecorderTool::Arecord => {
                command
                    .args(["-q", "-f", "S16_LE", "-r", "16000", "-c", "1", "-t", "wav"])
                    .arg(output);
            }
            RecorderTool::Ffmpeg => {
                command
                    .args([
                        "-hide_banner",
                        "-loglevel",
                        "error",
                        "-y",
                        "-f",
                        "pulse",
                        "-i",
                        "default",
                        "-ac",
                        "1",
                        "-ar",
                        "16000",
                    ])
                    .arg(output);
            }
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        command
    }
}

#[cfg(not(target_os = "windows"))]
#[async_trait]
impl AudioRecorder for CommandRecorder {
    fn status(&self) -> EngineStatus {
        match &self.tool {
            Some((tool, _)) => EngineStatus {
                available: true,
                engine: Some(
                    match tool {
                        RecorderTool::Parecord => "parecord (PulseAudio, local)",
                        RecorderTool::Arecord => "arecord (ALSA, local)",
                        RecorderTool::Ffmpeg => "ffmpeg (PulseAudio input, local)",
                    }
                    .into(),
                ),
                model: None,
                local: true,
                reason: None,
                install_hint: None,
            },
            None => EngineStatus {
                available: false,
                engine: None,
                model: None,
                local: true,
                reason: self.unavailable_reason.clone(),
                install_hint: Some(
                    "Install pulseaudio-utils (parecord), alsa-utils (arecord) or ffmpeg.".into(),
                ),
            },
        }
    }

    async fn start(&self) -> Result<(), LarpyError> {
        let mut active = self.active.lock().await;
        if active.is_some() {
            return Err(LarpyError::Voice("Microphone is already recording.".into()));
        }
        let Some((tool, executable)) = &self.tool else {
            return Err(LarpyError::VoiceUnavailable(
                self.unavailable_reason
                    .clone()
                    .unwrap_or_else(|| "Microphone recording is unavailable.".into()),
            ));
        };
        let path = Self::output_path();
        let mut command = Self::build_command(*tool, executable, &path);
        let mut child = command.spawn().map_err(|error| {
            LarpyError::Voice(format!("Could not start microphone recorder: {error}"))
        })?;
        // Catch immediate failure (missing device / denied permission).
        tokio::time::sleep(Duration::from_millis(120)).await;
        if let Ok(Some(status)) = child.try_wait() {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(LarpyError::Voice(format!(
                "Microphone recorder exited immediately (exit code {}). Check the microphone permission and input device.",
                status.code().unwrap_or(-1)
            )));
        }
        *active = Some(ActiveRecording {
            child,
            path,
            started: std::time::Instant::now(),
        });
        Ok(())
    }

    async fn stop(&self) -> Result<RecordedAudio, LarpyError> {
        let Some(recording) = self.active.lock().await.take() else {
            return Err(LarpyError::Voice(
                "No microphone recording is active.".into(),
            ));
        };
        let ActiveRecording {
            mut child,
            path,
            started,
        } = recording;
        // SIGINT lets parecord/arecord/ffmpeg finalize the WAV header.
        if let Some(pid) = child.id() {
            #[cfg(unix)]
            unsafe {
                libc::kill(pid as i32, libc::SIGINT);
            }
        }
        let wait_result = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
        if wait_result.is_err() {
            let _ = child.start_kill();
            let _ = child.wait().await;
        }
        let duration_ms = started.elapsed().as_millis() as u64;
        let bytes = tokio::fs::read(&path).await.unwrap_or_default();
        let _ = tokio::fs::remove_file(&path).await;
        if bytes.len() <= 44 {
            return Err(LarpyError::Voice(
                "No audio was recorded. Check the microphone permission and input device.".into(),
            ));
        }
        Ok(RecordedAudio {
            bytes,
            mime_type: "audio/wav".into(),
            duration_ms: duration_ms.max(1),
        })
    }

    async fn cancel(&self) -> Result<(), LarpyError> {
        if let Some(recording) = self.active.lock().await.take() {
            let ActiveRecording {
                mut child, path, ..
            } = recording;
            let _ = child.start_kill();
            let _ = child.wait().await;
            let _ = tokio::fs::remove_file(&path).await;
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod windows_recorder {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::Mutex as StdMutex;

    struct Active {
        stop: Arc<AtomicBool>,
        receiver: tokio::sync::oneshot::Receiver<Result<RecordedAudio, LarpyError>>,
    }

    pub struct CpalRecorder {
        available: bool,
        reason: Option<String>,
        active: tokio::sync::Mutex<Option<Active>>,
    }

    impl Default for CpalRecorder {
        fn default() -> Self {
            Self::new()
        }
    }

    impl CpalRecorder {
        pub fn new() -> Self {
            match cpal::default_host().default_input_device() {
                Some(_) => Self {
                    available: true,
                    reason: None,
                    active: tokio::sync::Mutex::new(None),
                },
                None => Self {
                    available: false,
                    reason: Some(
                        "No default Windows input device was found. Connect a microphone and check Windows privacy settings."
                            .into(),
                    ),
                    active: tokio::sync::Mutex::new(None),
                },
            }
        }
    }

    fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    fn record_thread(
        stop: Arc<AtomicBool>,
        ready: std::sync::mpsc::Sender<Result<(), String>>,
        done: tokio::sync::oneshot::Sender<Result<RecordedAudio, LarpyError>>,
        started: std::time::Instant,
    ) {
        let host = cpal::default_host();
        let Some(device) = host.default_input_device() else {
            let _ = ready.send(Err("No default input device was found.".into()));
            let _ = done.send(Err(LarpyError::Voice(
                "No default input device was found.".into(),
            )));
            return;
        };
        let config = match device.default_input_config() {
            Ok(config) => config,
            Err(error) => {
                let message = format!("Could not read microphone configuration: {error}");
                let _ = ready.send(Err(message.clone()));
                let _ = done.send(Err(LarpyError::Voice(message)));
                return;
            }
        };
        let sample_rate = config.sample_rate().0;
        let samples: Arc<StdMutex<Vec<f32>>> = Arc::new(StdMutex::new(Vec::new()));
        let error_message: Arc<StdMutex<Option<String>>> = Arc::new(StdMutex::new(None));
        let err_fn = {
            let error_message = Arc::clone(&error_message);
            move |error: cpal::StreamError| {
                if let Ok(mut slot) = error_message.lock() {
                    *slot = Some(error.to_string());
                }
            }
        };
        let stream_config: cpal::StreamConfig = config.clone().into();
        let stream_result: Result<cpal::Stream, cpal::BuildStreamError> = match config
            .sample_format()
        {
            cpal::SampleFormat::F32 => {
                let buffer = Arc::clone(&samples);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[f32], _| {
                        if let Ok(mut stored) = buffer.lock() {
                            stored.extend_from_slice(data);
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let buffer = Arc::clone(&samples);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[i16], _| {
                        if let Ok(mut stored) = buffer.lock() {
                            stored.extend(data.iter().map(|s| f32::from(*s) / 32768.0));
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let buffer = Arc::clone(&samples);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[u16], _| {
                        if let Ok(mut stored) = buffer.lock() {
                            stored.extend(data.iter().map(|s| (f32::from(*s) - 32768.0) / 32768.0));
                        }
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I32 => {
                let buffer = Arc::clone(&samples);
                device.build_input_stream(
                    &stream_config,
                    move |data: &[i32], _| {
                        if let Ok(mut stored) = buffer.lock() {
                            stored.extend(data.iter().map(|s| *s as f32 / 2_147_483_648.0_f32));
                        }
                    },
                    err_fn,
                    None,
                )
            }
            _ => Err(cpal::BuildStreamError::StreamConfigNotSupported),
        };
        let stream = match stream_result {
            Ok(stream) => stream,
            Err(error) => {
                let message = format!(
                    "Could not open microphone stream ({}): {error}",
                    config.sample_format()
                );
                let _ = ready.send(Err(message.clone()));
                let _ = done.send(Err(LarpyError::Voice(message)));
                return;
            }
        };
        if let Err(error) = stream.play() {
            let message = format!("Could not start microphone capture: {error}");
            let _ = ready.send(Err(message.clone()));
            let _ = done.send(Err(LarpyError::Voice(message)));
            return;
        }
        let _ = ready.send(Ok(()));
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(stream);
        if let Some(error) = error_message.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = done.send(Err(LarpyError::Voice(format!(
                "Microphone capture failed: {error}"
            ))));
            return;
        }
        let data = samples
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        if data.is_empty() {
            let _ = done.send(Err(LarpyError::Voice(
                "No audio was recorded. Check Windows microphone permissions.".into(),
            )));
            return;
        }
        let bytes = encode_wav(&data, sample_rate);
        let _ = done.send(Ok(RecordedAudio {
            bytes,
            mime_type: "audio/wav".into(),
            duration_ms: started.elapsed().as_millis().max(1) as u64,
        }));
    }

    #[async_trait]
    impl AudioRecorder for CpalRecorder {
        fn status(&self) -> EngineStatus {
            EngineStatus {
                available: self.available,
                engine: self
                    .available
                    .then(|| "Windows WASAPI microphone (local)".into()),
                model: None,
                local: true,
                reason: self.reason.clone(),
                install_hint: self
                    .available
                    .then_some(String::new())
                    .filter(|v| !v.is_empty()),
            }
        }

        async fn start(&self) -> Result<(), LarpyError> {
            let mut active = self.active.lock().await;
            if active.is_some() {
                return Err(LarpyError::Voice("Microphone is already recording.".into()));
            }
            if !self.available {
                return Err(LarpyError::VoiceUnavailable(
                    self.reason
                        .clone()
                        .unwrap_or_else(|| "Microphone recording is unavailable.".into()),
                ));
            }
            let stop = Arc::new(AtomicBool::new(false));
            let (ready_tx, ready_rx) = std::sync::mpsc::channel();
            let (done_tx, done_rx) = tokio::sync::oneshot::channel();
            let stop_thread = Arc::clone(&stop);
            let started = std::time::Instant::now();
            std::thread::Builder::new()
                .name("larpy-voice-capture".into())
                .spawn(move || record_thread(stop_thread, ready_tx, done_tx, started))
                .map_err(|error| {
                    LarpyError::Voice(format!("Could not start microphone thread: {error}"))
                })?;
            match tokio::task::spawn_blocking(move || ready_rx.recv_timeout(Duration::from_secs(3)))
                .await
            {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(message))) => return Err(LarpyError::Voice(message)),
                _ => {
                    return Err(LarpyError::Voice(
                        "Timed out while opening the microphone.".into(),
                    ))
                }
            }
            *active = Some(Active {
                stop,
                receiver: done_rx,
            });
            Ok(())
        }

        async fn stop(&self) -> Result<RecordedAudio, LarpyError> {
            let Some(active) = self.active.lock().await.take() else {
                return Err(LarpyError::Voice(
                    "No microphone recording is active.".into(),
                ));
            };
            active.stop.store(true, Ordering::SeqCst);
            match tokio::time::timeout(Duration::from_secs(4), active.receiver).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err(LarpyError::Voice(
                    "Microphone capture ended unexpectedly.".into(),
                )),
                Err(_) => Err(LarpyError::Voice(
                    "Timed out while stopping microphone capture.".into(),
                )),
            }
        }

        async fn cancel(&self) -> Result<(), LarpyError> {
            if let Some(active) = self.active.lock().await.take() {
                active.stop.store(true, Ordering::SeqCst);
                let _ = tokio::time::timeout(Duration::from_secs(2), active.receiver).await;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes_map_for_english_and_persian() {
        assert_eq!(
            language_to_whisper_code(Some("en-US")).as_deref(),
            Some("en")
        );
        assert_eq!(
            language_to_whisper_code(Some("fa-IR")).as_deref(),
            Some("fa")
        );
        assert_eq!(language_to_whisper_code(Some("fa")).as_deref(), Some("fa"));
        assert_eq!(language_to_whisper_code(Some("auto")), None);
        assert_eq!(language_to_whisper_code(Some("")), None);
        assert_eq!(language_to_whisper_code(None), None);
        assert_eq!(language_to_whisper_code(Some("bad language!")), None);
    }
}
