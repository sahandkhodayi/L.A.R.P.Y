//! Optional local CPU OCR engine boundary with the Python Pix2Text worker.
//!
//! The main Rust application never depends on Python for chat, storage,
//! settings or UI. Pix2Text remains an optional isolated worker behind the
//! `OcrEngine` trait until a Rust-native OCR engine replaces it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::Value;
use uuid::Uuid;

use larpy_core::models::{ExtractionBlock, ExtractionWarning};
use larpy_core::LarpyError;

use crate::formatter::{format_ocr_blocks, parse_worker_blocks, DEFAULT_LOW_CONFIDENCE};

pub const DEFAULT_OCR_TIMEOUT: Duration = Duration::from_secs(180);
const PIX2TEXT_INSTALL_HINT: &str = "Install the optional local OCR extra: pip install -e \".[ocr]\" (or set LARPY_PYTHON to an interpreter that has Pix2Text).";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrAvailability {
    pub available: bool,
    pub engine: String,
    pub version: Option<String>,
    pub reason: Option<String>,
    pub install_hint: Option<String>,
}

impl OcrAvailability {
    pub fn unavailable(
        engine: &str,
        reason: impl Into<String>,
        install_hint: Option<String>,
    ) -> Self {
        Self {
            available: false,
            engine: engine.to_string(),
            version: None,
            reason: Some(reason.into()),
            install_hint,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawOcrOutput {
    pub engine_name: String,
    pub engine_version: Option<String>,
    pub raw_blocks: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct OcrOutcome {
    pub markdown: String,
    pub blocks: Vec<ExtractionBlock>,
    pub warnings: Vec<ExtractionWarning>,
    pub engine_name: String,
    pub engine_version: Option<String>,
    pub min_confidence: Option<f64>,
    pub uncertain_count: usize,
}

#[async_trait]
pub trait OcrEngine: Send + Sync {
    fn availability(&self) -> OcrAvailability;
    async fn recognize(&self, image_path: &Path) -> Result<RawOcrOutput, LarpyError>;
}

/// Format raw OCR blocks into the Reader's Markdown/LaTeX outcome.
pub fn format_ocr_outcome(
    output: RawOcrOutput,
    low_confidence_threshold: f64,
) -> Result<OcrOutcome, LarpyError> {
    if output.raw_blocks.is_empty() {
        return Err(LarpyError::Ocr(
            "No readable text or mathematical formulas were recognized.".into(),
        ));
    }
    let formatted = format_ocr_blocks(&output.raw_blocks, low_confidence_threshold);
    if formatted.markdown.trim().is_empty() {
        return Err(LarpyError::Ocr(
            "No readable text or mathematical formulas were recognized.".into(),
        ));
    }
    Ok(OcrOutcome {
        markdown: formatted.markdown,
        blocks: formatted.blocks,
        warnings: formatted.warnings,
        engine_name: output.engine_name,
        engine_version: output.engine_version,
        min_confidence: formatted.min_confidence,
        uncertain_count: formatted.uncertain_count,
    })
}

const OCR_WORKER_SCRIPT: &str = r#"
import json, sys
image_path, output_path = sys.argv[1], sys.argv[2]
def write(payload):
    with open(output_path, "w", encoding="utf-8") as handle:
        json.dump(payload, handle, ensure_ascii=False)
def plain(value):
    if hasattr(value, "tolist"):
        try:
            return value.tolist()
        except Exception:
            pass
    if isinstance(value, dict):
        return {str(k): plain(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [plain(v) for v in value]
    if isinstance(value, (str, int, float, bool)) or value is None:
        return value
    return str(value)
try:
    from pix2text import Pix2Text
except Exception as exc:
    write({"error": "unavailable", "message": "Pix2Text is not installed or could not be imported. Install the optional local OCR extra: pip install -e \".[ocr]\""})
    sys.exit(3)
try:
    import importlib.metadata as metadata
    version = metadata.version("pix2text")
except Exception:
    version = None
try:
    engine = Pix2Text.from_config(enable_formula=True, enable_table=False, device="cpu")
    result = engine.recognize(image_path, file_type="text_formula", return_text=False)
    if isinstance(result, dict):
        blocks = [result]
    elif isinstance(result, list):
        blocks = result
    else:
        blocks = []
    write({"engine": "pix2text", "version": version, "blocks": plain(blocks)})
except Exception as exc:
    write({"error": "ocr_failed", "message": type(exc).__name__ + ": " + str(exc)[:300]})
    sys.exit(4)
"#;

const PIX2TEXT_CHECK_SCRIPT: &str = r#"
import importlib.util, json
spec = importlib.util.find_spec("pix2text")
version = None
if spec is not None:
    try:
        import importlib.metadata as metadata
        version = metadata.version("pix2text")
    except Exception:
        version = None
print(json.dumps({"available": spec is not None, "version": version}))
"#;

#[derive(Debug, Clone)]
pub struct PythonPix2TextWorker {
    python: Option<PathBuf>,
    timeout: Duration,
    low_confidence_threshold: f64,
}

impl Default for PythonPix2TextWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl PythonPix2TextWorker {
    pub fn new() -> Self {
        let python = std::env::var_os("LARPY_PYTHON")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let timeout = std::env::var("LARPY_OCR_TIMEOUT")
            .ok()
            .and_then(|raw| raw.parse::<f64>().ok())
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .map(Duration::from_secs_f64)
            .unwrap_or(DEFAULT_OCR_TIMEOUT);
        Self {
            python,
            timeout,
            low_confidence_threshold: DEFAULT_LOW_CONFIDENCE,
        }
    }

    pub fn with_python(mut self, python: impl Into<PathBuf>) -> Self {
        self.python = Some(python.into());
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_low_confidence_threshold(mut self, threshold: f64) -> Self {
        self.low_confidence_threshold = threshold;
        self
    }

    fn python_candidates(&self) -> Vec<PathBuf> {
        if let Some(explicit) = &self.python {
            return vec![explicit.clone()];
        }
        let mut candidates = Vec::new();
        if cfg!(target_os = "windows") {
            candidates.push(PathBuf::from("python"));
        } else {
            candidates.push(PathBuf::from("python3"));
            candidates.push(PathBuf::from("python"));
        }
        candidates
    }

    fn check_interpreter(&self, python: &Path) -> Result<Option<Option<String>>, String> {
        let mut command = Command::new(python);
        command
            .args(["-c", PIX2TEXT_CHECK_SCRIPT])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if started.elapsed() > Duration::from_secs(5) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("interpreter availability check timed out".into());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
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
        let payload: Value = serde_json::from_str(line.trim())
            .map_err(|_| "availability check returned invalid JSON".to_string())?;
        let available = payload
            .get("available")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let version = payload
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_string);
        if available {
            Ok(Some(version))
        } else {
            Ok(None)
        }
    }
}

#[async_trait]
impl OcrEngine for PythonPix2TextWorker {
    fn availability(&self) -> OcrAvailability {
        let candidates = self.python_candidates();
        let mut last_error = None;
        for candidate in &candidates {
            match self.check_interpreter(candidate) {
                Ok(Some(version)) => {
                    return OcrAvailability {
                        available: true,
                        engine: "pix2text".into(),
                        version,
                        reason: None,
                        install_hint: None,
                    }
                }
                Ok(None) => {
                    return OcrAvailability::unavailable(
                        "pix2text",
                        format!(
                            "Local OCR engine Pix2Text is not installed for interpreter {}. Capture, preview, manual editing, saving and chat still work without OCR.",
                            candidate.display()
                        ),
                        Some(PIX2TEXT_INSTALL_HINT.into()),
                    )
                }
                Err(error) => last_error = Some(format!("{}: {error}", candidate.display())),
            }
        }
        OcrAvailability::unavailable(
            "pix2text",
            format!(
                "No usable Python interpreter was found for the optional Pix2Text OCR worker ({}). The Rust app does not require Python for chat, Reader preview, storage, settings or UI.",
                last_error.unwrap_or_else(|| "no interpreter configured".into())
            ),
            Some(PIX2TEXT_INSTALL_HINT.into()),
        )
    }

    async fn recognize(&self, image_path: &Path) -> Result<RawOcrOutput, LarpyError> {
        if !tokio::fs::try_exists(image_path).await.unwrap_or(false) {
            return Err(LarpyError::Ocr(
                "The image for OCR is no longer available. Capture or import it again.".into(),
            ));
        }
        let output_path =
            std::env::temp_dir().join(format!("larpy-ocr-{}.json", Uuid::new_v4().simple()));
        let candidates = self.python_candidates();
        let mut last_spawn_error = None;
        for python in candidates {
            let mut command = tokio::process::Command::new(&python);
            command
                .arg("-c")
                .arg(OCR_WORKER_SCRIPT)
                .arg(image_path)
                .arg(&output_path)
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
                    let _ = tokio::fs::remove_file(&output_path).await;
                    return Err(LarpyError::Ocr(format!(
                        "Local OCR timed out after {} seconds. Try a smaller image or increase LARPY_OCR_TIMEOUT.",
                        self.timeout.as_secs_f64()
                    )));
                }
                Ok(Err(error)) => {
                    let _ = tokio::fs::remove_file(&output_path).await;
                    return Err(LarpyError::Ocr(format!(
                        "Local OCR worker failed ({error})."
                    )));
                }
                Ok(Ok(output)) => output,
            };
            let payload = match tokio::fs::read_to_string(&output_path).await {
                Ok(raw) => serde_json::from_str::<Value>(&raw).ok(),
                Err(_) => None,
            };
            let _ = tokio::fs::remove_file(&output_path).await;
            if let Some(payload) = payload {
                if let Some(error_kind) = payload.get("error").and_then(Value::as_str) {
                    let message = payload
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Local OCR failed.")
                        .to_string();
                    if error_kind == "unavailable" {
                        return Err(LarpyError::OcrUnavailable(message));
                    }
                    return Err(LarpyError::Ocr(message));
                }
                let engine_name = payload
                    .get("engine")
                    .and_then(Value::as_str)
                    .unwrap_or("pix2text")
                    .to_string();
                let engine_version = payload
                    .get("version")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let raw_blocks = parse_worker_blocks(&payload)?;
                return Ok(RawOcrOutput {
                    engine_name,
                    engine_version,
                    raw_blocks,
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
                return Err(LarpyError::Ocr(
                    "Local OCR returned an unexpected empty result.".into(),
                ));
            }
            return Err(LarpyError::Ocr(format!(
                "Local OCR worker failed (exit code {}).{}",
                output.status.code().unwrap_or(-1),
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(" {detail}")
                }
            )));
        }
        Err(LarpyError::OcrUnavailable(format!(
            "No Python interpreter was found for the optional Pix2Text OCR worker ({}). Reader preview, manual editing, saving and chat still work; install {}",
            last_spawn_error.unwrap_or_else(|| "python3/python not on PATH".into()),
            PIX2TEXT_INSTALL_HINT
        )))
    }
}

impl PythonPix2TextWorker {
    pub fn low_confidence_threshold(&self) -> f64 {
        self.low_confidence_threshold
    }
}
