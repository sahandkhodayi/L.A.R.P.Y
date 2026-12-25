//! Local application preferences (never contains API keys).

use serde::Serialize;
use serde_json::Value;

pub const DEFAULT_WIDTH: u32 = 420;
pub const DEFAULT_HEIGHT: u32 = 640;
pub const COMPACT_WIDTH: u32 = 420;
pub const COMPACT_HEIGHT: u32 = 640;
pub const EXPANDED_WIDTH: u32 = 920;
pub const EXPANDED_HEIGHT: u32 = 700;
pub const MIN_WIDTH: u32 = 360;
pub const MAX_WIDTH: u32 = 2200;
pub const MIN_HEIGHT: u32 = 480;
pub const MAX_HEIGHT: u32 = 1600;
pub const DEFAULT_TTS_RATE: f64 = 1.0;
pub const MIN_TTS_RATE: f64 = 0.5;
pub const MAX_TTS_RATE: f64 = 2.0;
pub const DEFAULT_STT_LANGUAGE: &str = "en-US";
pub const VALID_THEMES: &[&str] = &["midnight", "phosphor", "amber"];
pub const VALID_VOICE_ENGINES: &[&str] = &["auto", "browser", "local"];
const MAX_VOICE_NAME_LENGTH: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppPreferences {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub on_top: bool,
    pub theme: String,
    pub compact: bool,
    pub voice_enabled: bool,
    pub voice_consent: bool,
    pub auto_speak: bool,
    pub tts_muted: bool,
    pub tts_rate: f64,
    pub tts_voice: String,
    pub stt_language: String,
    pub voice_input_engine: String,
    pub reduced_motion: bool,
    pub auto_send_voice: bool,
    pub base_url_override: Option<String>,
    pub model_override: Option<String>,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            x: None,
            y: None,
            on_top: false,
            theme: "midnight".into(),
            compact: true,
            voice_enabled: true,
            voice_consent: false,
            auto_speak: false,
            tts_muted: false,
            tts_rate: DEFAULT_TTS_RATE,
            tts_voice: String::new(),
            stt_language: DEFAULT_STT_LANGUAGE.into(),
            voice_input_engine: "auto".into(),
            reduced_motion: false,
            auto_send_voice: true,
            base_url_override: None,
            model_override: None,
        }
    }
}

impl AppPreferences {
    /// Parse legacy `desktop.json` or current preferences JSON tolerantly.
    pub fn from_json_str(raw: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            return Self::default();
        };
        Self::from_value(&value)
    }

    pub fn from_value(value: &Value) -> Self {
        let Some(object) = value.as_object() else {
            return Self::default();
        };
        let defaults = Self::default();
        let int = |key: &str| -> Option<i64> { object.get(key).and_then(Value::as_i64) };
        let boolean = |key: &str, fallback: bool| -> bool {
            object.get(key).and_then(Value::as_bool).unwrap_or(fallback)
        };
        let unsigned = |key: &str, fallback: u32| -> u32 {
            int(key)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(fallback)
        };
        let string = |key: &str, fallback: &str| -> String {
            object
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| fallback.to_string())
        };
        Self {
            width: unsigned("width", defaults.width),
            height: unsigned("height", defaults.height),
            x: int("x").and_then(|v| i32::try_from(v).ok()),
            y: int("y").and_then(|v| i32::try_from(v).ok()),
            on_top: boolean("on_top", defaults.on_top),
            theme: string("theme", &defaults.theme),
            compact: boolean("compact", defaults.compact),
            voice_enabled: boolean("voice_enabled", defaults.voice_enabled),
            voice_consent: boolean("voice_consent", defaults.voice_consent),
            auto_speak: boolean("auto_speak", defaults.auto_speak),
            tts_muted: boolean("tts_muted", defaults.tts_muted),
            tts_rate: object
                .get("tts_rate")
                .and_then(Value::as_f64)
                .unwrap_or(defaults.tts_rate),
            tts_voice: string("tts_voice", &defaults.tts_voice),
            stt_language: string("stt_language", &defaults.stt_language),
            voice_input_engine: string("voice_input_engine", &defaults.voice_input_engine),
            reduced_motion: boolean("reduced_motion", defaults.reduced_motion),
            auto_send_voice: boolean("auto_send_voice", defaults.auto_send_voice),
            base_url_override: object
                .get("base_url_override")
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
                .map(str::to_string),
            model_override: object
                .get("model_override")
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
                .map(str::to_string),
        }
        .validated()
    }

    pub fn validated(self) -> Self {
        let width = if (MIN_WIDTH..=MAX_WIDTH).contains(&self.width) {
            self.width
        } else {
            DEFAULT_WIDTH
        };
        let height = if (MIN_HEIGHT..=MAX_HEIGHT).contains(&self.height) {
            self.height
        } else {
            DEFAULT_HEIGHT
        };
        let theme = if VALID_THEMES.contains(&self.theme.as_str()) {
            self.theme
        } else {
            "midnight".into()
        };
        let voice_input_engine = if VALID_VOICE_ENGINES.contains(&self.voice_input_engine.as_str())
        {
            self.voice_input_engine
        } else {
            "auto".into()
        };
        let tts_rate = if !self.tts_rate.is_finite() {
            DEFAULT_TTS_RATE
        } else {
            ((self.tts_rate.clamp(MIN_TTS_RATE, MAX_TTS_RATE) * 100.0).round()) / 100.0
        };
        let stt_language = validate_language(&self.stt_language);
        let tts_voice: String = self
            .tts_voice
            .trim()
            .chars()
            .take(MAX_VOICE_NAME_LENGTH)
            .collect();
        Self {
            width,
            height,
            x: self.x,
            y: self.y,
            on_top: self.on_top,
            theme,
            compact: self.compact,
            voice_enabled: self.voice_enabled,
            voice_consent: self.voice_consent,
            auto_speak: self.auto_speak,
            tts_muted: self.tts_muted,
            tts_rate,
            tts_voice,
            stt_language,
            voice_input_engine,
            reduced_motion: self.reduced_motion,
            auto_send_voice: self.auto_send_voice,
            base_url_override: self
                .base_url_override
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            model_override: self
                .model_override
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
        }
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }
}

fn validate_language(value: &str) -> String {
    let candidate = value.trim();
    if candidate.is_empty() || candidate.len() > 16 || !valid_language_tag(candidate) {
        return DEFAULT_STT_LANGUAGE.to_string();
    }
    candidate.to_string()
}

fn valid_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for part in parts {
        if !(2..=8).contains(&part.len()) || !part.chars().all(|c| c.is_ascii_alphanumeric()) {
            return false;
        }
    }
    true
}
