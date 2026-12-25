//! Local image validation, import, preview and managed capture storage.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Utc};
use image::{DynamicImage, ImageFormat, ImageReader};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use larpy_core::LarpyError;

pub const MAX_IMAGE_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_IMAGE_PIXELS: u64 = 60_000_000;

#[derive(Debug, Clone)]
pub struct ValidatedImage {
    pub width: u32,
    pub height: u32,
    pub format_name: &'static str,
    pub extension: &'static str,
}

#[derive(Debug, Clone)]
pub struct PreviewImage {
    pub png_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct ImportedCapture {
    pub capture_id: String,
    pub temp_path: PathBuf,
    pub width: i64,
    pub height: i64,
    pub sha256: String,
    pub source_kind: String,
    pub source_label: String,
    pub captured_at: DateTime<Utc>,
    pub original_filename: Option<String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn validate_image_bytes(bytes: &[u8]) -> Result<ValidatedImage, LarpyError> {
    if bytes.is_empty() {
        return Err(LarpyError::Capture("The selected image is empty.".into()));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(LarpyError::Capture(format!(
            "The image is too large (maximum {} MB).",
            MAX_IMAGE_BYTES / (1024 * 1024)
        )));
    }
    let format = image::guess_format(bytes)
        .map_err(|_| LarpyError::Capture("The file is not a valid or readable image.".into()))?;
    let (format_name, extension) = match format {
        ImageFormat::Png => ("PNG", "png"),
        ImageFormat::Jpeg => ("JPEG", "jpg"),
        ImageFormat::WebP => ("WEBP", "webp"),
        ImageFormat::Bmp => ("BMP", "bmp"),
        _ => {
            return Err(LarpyError::Capture(
                "Unsupported image format. Use PNG, JPEG, WEBP, or BMP.".into(),
            ))
        }
    };
    let reader = ImageReader::with_format(Cursor::new(bytes), format);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| LarpyError::Capture("The file is not a valid or readable image.".into()))?;
    if width == 0 || height == 0 {
        return Err(LarpyError::Capture(
            "The image has invalid dimensions.".into(),
        ));
    }
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Err(LarpyError::Capture(
            "The image dimensions are too large to process safely.".into(),
        ));
    }
    // Fully decode to verify integrity and catch truncated files.
    image::load_from_memory_with_format(bytes, format)
        .map_err(|_| LarpyError::Capture("The file is not a valid or readable image.".into()))?;
    Ok(ValidatedImage {
        width,
        height,
        format_name,
        extension,
    })
}

pub fn preview_png_from_bytes(
    bytes: &[u8],
    max_dimension: u32,
) -> Result<PreviewImage, LarpyError> {
    let image = image::load_from_memory(bytes)
        .map_err(|_| LarpyError::Capture("Could not prepare the image preview.".into()))?;
    let max_dimension = max_dimension.max(64);
    let thumbnail = if image.width() <= max_dimension && image.height() <= max_dimension {
        image
    } else {
        image.thumbnail(max_dimension, max_dimension)
    };
    let width = thumbnail.width();
    let height = thumbnail.height();
    let mut buffer = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(thumbnail.to_rgba8())
        .write_to(&mut buffer, ImageFormat::Png)
        .map_err(|_| LarpyError::Capture("Could not prepare the image preview.".into()))?;
    Ok(PreviewImage {
        png_bytes: buffer.into_inner(),
        width,
        height,
    })
}

pub fn preview_png_from_path(path: &Path, max_dimension: u32) -> Result<PreviewImage, LarpyError> {
    let bytes = std::fs::read(path)
        .map_err(|_| LarpyError::Capture("The captured image is no longer available.".into()))?;
    preview_png_from_bytes(&bytes, max_dimension)
}

fn format_capture_time(value: DateTime<Utc>) -> String {
    value.with_timezone(&Local).format("%H:%M").to_string()
}

pub fn format_source_label(
    source_kind: &str,
    captured_at: DateTime<Utc>,
    original_filename: Option<&str>,
) -> String {
    let time_text = format_capture_time(captured_at);
    match source_kind {
        "screen_region" => format!("Captured page · {time_text}"),
        "screen_full" => format!("Full screen capture · {time_text}"),
        "clipboard" => format!("Clipboard image · {time_text}"),
        "image_file" => {
            if let Some(original) = original_filename {
                let normalized = original.replace('\\', "/");
                let trimmed = normalized.trim_end_matches('/');
                let base = trimmed.rsplit('/').next().unwrap_or("");
                let safe_name: String = base
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(60)
                    .collect();
                let label = if safe_name.is_empty() {
                    "image"
                } else {
                    safe_name.as_str()
                };
                format!("Imported image · {label} · {time_text}")
            } else {
                format!("Imported image · {time_text}")
            }
        }
        _ => format!("Captured image · {time_text}"),
    }
}

#[cfg(unix)]
fn restrict_dir(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o700);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(not(unix))]
fn restrict_dir(_path: &Path) {}

#[cfg(unix)]
fn restrict_file(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(0o600);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(not(unix))]
fn restrict_file(_path: &Path) {}

pub struct Captures {
    base_dir: PathBuf,
    temp_dir: PathBuf,
    saved_dir: PathBuf,
}

impl Captures {
    pub fn new(base_dir: impl AsRef<Path>) -> Result<Self, LarpyError> {
        let base_dir = base_dir.as_ref().to_path_buf();
        let temp_dir = base_dir.join("temp");
        let saved_dir = base_dir.join("saved");
        for directory in [&base_dir, &temp_dir, &saved_dir] {
            std::fs::create_dir_all(directory).map_err(|error| {
                LarpyError::Capture(format!("Could not prepare the captures folder: {error}"))
            })?;
            restrict_dir(directory);
        }
        Ok(Self {
            base_dir,
            temp_dir,
            saved_dir,
        })
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    pub fn temp_dir(&self) -> &Path {
        &self.temp_dir
    }

    pub fn saved_dir(&self) -> &Path {
        &self.saved_dir
    }

    pub fn import_file(&self, path: &Path) -> Result<ImportedCapture, LarpyError> {
        let bytes = std::fs::read(path).map_err(|error| {
            LarpyError::Capture(format!("Could not read the selected image: {error}"))
        })?;
        let filename = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string());
        self.import_bytes(&bytes, "image_file", filename.as_deref())
    }

    pub fn import_bytes(
        &self,
        bytes: &[u8],
        source_kind: &str,
        original_filename: Option<&str>,
    ) -> Result<ImportedCapture, LarpyError> {
        if !matches!(
            source_kind,
            "screen_region" | "screen_full" | "image_file" | "clipboard"
        ) {
            return Err(LarpyError::Capture(
                "Unsupported capture source kind.".into(),
            ));
        }
        let validated = validate_image_bytes(bytes)?;
        let capture_id = Uuid::new_v4().simple().to_string();
        let temp_path = self
            .temp_dir
            .join(format!("{capture_id}.{}", validated.extension));
        std::fs::write(&temp_path, bytes).map_err(|error| {
            LarpyError::Capture(format!("Could not store the captured image: {error}"))
        })?;
        restrict_file(&temp_path);
        let captured_at = Utc::now();
        let source_label = format_source_label(source_kind, captured_at, original_filename);
        Ok(ImportedCapture {
            capture_id,
            temp_path,
            width: i64::from(validated.width),
            height: i64::from(validated.height),
            sha256: sha256_hex(bytes),
            source_kind: source_kind.to_string(),
            source_label,
            captured_at,
            original_filename: original_filename.map(str::to_string),
        })
    }

    pub fn temp_path(&self, capture_id: &str) -> Option<PathBuf> {
        if !is_capture_id(capture_id) {
            return None;
        }
        let entries = std::fs::read_dir(&self.temp_dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with(capture_id) && name[capture_id.len()..].starts_with('.') {
                return Some(path);
            }
        }
        None
    }

    pub fn saved_path_for_temp(&self, temp_path: &Path) -> Result<PathBuf, LarpyError> {
        let Some(name) = temp_path.file_name() else {
            return Err(LarpyError::Capture(
                "The captured image path is invalid.".into(),
            ));
        };
        let target = self.saved_dir.join(name);
        std::fs::copy(temp_path, &target).map_err(|error| {
            LarpyError::Capture(format!(
                "Could not save the captured image locally: {error}"
            ))
        })?;
        restrict_file(&target);
        Ok(target)
    }

    pub fn discard(&self, capture_id: &str) {
        if let Some(path) = self.temp_path(capture_id) {
            let _ = std::fs::remove_file(path);
        }
    }

    pub fn discard_saved_path(&self, saved_path: &str) {
        let candidate = Path::new(saved_path);
        let Ok(canonical_saved) = self.saved_dir.canonicalize() else {
            return;
        };
        let Ok(canonical_candidate) = candidate.canonicalize() else {
            return;
        };
        if canonical_candidate.starts_with(&canonical_saved) && canonical_candidate.is_file() {
            let _ = std::fs::remove_file(canonical_candidate);
        }
    }

    pub fn cleanup_temp(&self) -> usize {
        let Ok(entries) = std::fs::read_dir(&self.temp_dir) else {
            return 0;
        };
        let mut removed = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && std::fs::remove_file(path).is_ok() {
                removed += 1;
            }
        }
        removed
    }
}

fn is_capture_id(value: &str) -> bool {
    value.len() == 32 && value.chars().all(|ch| ch.is_ascii_hexdigit())
}
