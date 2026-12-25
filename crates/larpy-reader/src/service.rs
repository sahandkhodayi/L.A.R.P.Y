//! Reader workflow service: capture/import → preview → OCR → saved pages.

use std::path::Path;
use std::sync::Arc;

use larpy_core::models::{
    ExtractionRecord, ExtractionStatus, ExtractionWarning, MessageSource, NewExtraction, ReaderMode,
};
use larpy_core::store::{ExtractionResultUpdate, LarpyStore};
use larpy_core::LarpyError;

use crate::capture::{Captures, PreviewImage};
use crate::ocr::{format_ocr_outcome, OcrAvailability, OcrEngine};

#[derive(Debug, Clone)]
pub struct ReaderCapabilities {
    pub capture_supported: bool,
    pub capture_methods: Vec<String>,
    pub capture_notes: Vec<String>,
    pub ocr: OcrAvailability,
}

pub struct ReaderService {
    store: Arc<dyn LarpyStore>,
    captures: Captures,
    ocr: Arc<dyn OcrEngine>,
    low_confidence_threshold: f64,
}

impl ReaderService {
    pub fn new(
        store: Arc<dyn LarpyStore>,
        captures: Captures,
        ocr: Arc<dyn OcrEngine>,
        low_confidence_threshold: f64,
    ) -> Self {
        Self {
            store,
            captures,
            ocr,
            low_confidence_threshold,
        }
    }

    pub fn store(&self) -> Arc<dyn LarpyStore> {
        Arc::clone(&self.store)
    }

    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    pub fn capabilities(&self) -> ReaderCapabilities {
        let capture = larpy_platform::screen_capture_info();
        ReaderCapabilities {
            capture_supported: capture.supported,
            capture_methods: capture.methods,
            capture_notes: capture.notes,
            ocr: self.ocr.availability(),
        }
    }

    pub fn list(&self, limit: usize) -> Result<Vec<ExtractionRecord>, LarpyError> {
        self.store.list_extractions(limit)
    }

    pub fn require_extraction(&self, id: i64) -> Result<ExtractionRecord, LarpyError> {
        self.store.get_extraction(id)?.ok_or_else(|| {
            LarpyError::ExtractionNotFound(format!("Saved page #{id} was not found."))
        })
    }

    fn record_import(
        &self,
        source_kind: &str,
        filename: Option<&str>,
        bytes: &[u8],
    ) -> Result<ExtractionRecord, LarpyError> {
        let imported = self.captures.import_bytes(bytes, source_kind, filename)?;
        let mut input = NewExtraction::new(
            imported.capture_id,
            imported.captured_at,
            imported.source_kind,
            imported.source_label,
        );
        input.image_sha256 = Some(imported.sha256);
        input.width = Some(imported.width);
        input.height = Some(imported.height);
        match self.store.create_extraction(&input) {
            Ok(record) => Ok(record),
            Err(error) => {
                let _ = std::fs::remove_file(&imported.temp_path);
                Err(error)
            }
        }
    }

    pub fn import_file(&self, path: &Path) -> Result<ExtractionRecord, LarpyError> {
        let bytes = std::fs::read(path).map_err(|error| {
            LarpyError::Capture(format!("Could not read the selected image: {error}"))
        })?;
        let filename = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string());
        self.record_import("image_file", filename.as_deref(), &bytes)
    }

    pub fn import_bytes(
        &self,
        bytes: &[u8],
        source_kind: &str,
        filename: Option<&str>,
    ) -> Result<ExtractionRecord, LarpyError> {
        self.record_import(source_kind, filename, bytes)
    }

    /// Capture a user-selected screen region after an explicit action, then preview locally.
    /// Returns `Ok(None)` when the user cancelled the selector with Escape.
    pub fn capture_region(&self) -> Result<Option<ExtractionRecord>, LarpyError> {
        let temp_capture = self
            .captures
            .temp_dir()
            .join(format!("screen-{}.png", uuid::Uuid::new_v4().simple()));
        let outcome = larpy_platform::capture_region_png(&temp_capture);
        let record = match outcome {
            Ok(larpy_platform::RegionCaptureOutcome::Cancelled) => {
                let _ = std::fs::remove_file(&temp_capture);
                Ok(None)
            }
            Ok(larpy_platform::RegionCaptureOutcome::Captured { .. }) => {
                let bytes = std::fs::read(&temp_capture).map_err(|error| {
                    LarpyError::Capture(format!("Could not read the captured region: {error}"))
                });
                let _ = std::fs::remove_file(&temp_capture);
                let bytes = bytes?;
                self.record_import("screen_region", None, &bytes).map(Some)
            }
            Err(error) => {
                let _ = std::fs::remove_file(&temp_capture);
                Err(error)
            }
        };
        record
    }

    pub fn preview_for_record(
        &self,
        record: &ExtractionRecord,
    ) -> Result<Option<PreviewImage>, LarpyError> {
        if let Some(saved) = &record.image_path {
            let path = Path::new(saved);
            if path.is_file() {
                return crate::capture::preview_png_from_path(path, 1400).map(Some);
            }
        }
        if let Some(temp) = self.captures.temp_path(&record.capture_id) {
            return crate::capture::preview_png_from_path(&temp, 1400).map(Some);
        }
        Ok(None)
    }

    fn image_for_ocr(&self, record: &ExtractionRecord) -> Option<std::path::PathBuf> {
        if let Some(saved) = &record.image_path {
            let path = std::path::PathBuf::from(saved);
            if path.is_file() {
                return Some(path);
            }
        }
        self.captures.temp_path(&record.capture_id)
    }

    pub async fn run_ocr(&self, extraction_id: i64) -> Result<ExtractionRecord, LarpyError> {
        let record = self.require_extraction(extraction_id)?;
        let Some(image_path) = self.image_for_ocr(&record) else {
            return Err(LarpyError::Capture(
                "The captured image is no longer available. Capture or import it again.".into(),
            ));
        };
        let recognized = self.ocr.recognize(&image_path).await;
        let outcome = match recognized {
            Ok(output) => match format_ocr_outcome(output, self.low_confidence_threshold) {
                Ok(outcome) => outcome,
                Err(error) => {
                    let _ = self.store.set_extraction_status(
                        record.id,
                        ExtractionStatus::Failed.as_str(),
                        None,
                    );
                    return Err(error);
                }
            },
            Err(error) => {
                let _ = self.store.set_extraction_status(
                    record.id,
                    ExtractionStatus::Failed.as_str(),
                    None,
                );
                return Err(error);
            }
        };
        let update = ExtractionResultUpdate {
            markdown: outcome.markdown,
            blocks: outcome.blocks,
            warnings: outcome.warnings,
            ocr_engine: outcome.engine_name,
            ocr_version: outcome.engine_version,
            status: ExtractionStatus::Ready.as_str().to_string(),
        };
        let updated = self.store.update_extraction_result(record.id, &update)?;
        updated.ok_or_else(|| {
            LarpyError::ExtractionNotFound(format!("Saved page #{} was not found.", record.id))
        })
    }

    pub fn update_markdown(
        &self,
        extraction_id: i64,
        markdown: &str,
    ) -> Result<ExtractionRecord, LarpyError> {
        let record = self.require_extraction(extraction_id)?;
        self.store
            .update_extraction_markdown(record.id, markdown, None)?
            .ok_or_else(|| {
                LarpyError::ExtractionNotFound(format!("Saved page #{} was not found.", record.id))
            })
    }

    pub fn save_page(
        &self,
        extraction_id: i64,
        markdown: Option<&str>,
    ) -> Result<ExtractionRecord, LarpyError> {
        let mut record = self.require_extraction(extraction_id)?;
        if let Some(markdown) = markdown {
            record = self
                .store
                .update_extraction_markdown(record.id, markdown, None)?
                .ok_or_else(|| {
                    LarpyError::ExtractionNotFound(format!(
                        "Saved page #{} was not found.",
                        record.id
                    ))
                })?;
        }
        if record.image_path.is_none() {
            if let Some(temp_path) = self.captures.temp_path(&record.capture_id) {
                match self.captures.saved_path_for_temp(&temp_path) {
                    Ok(saved_path) => {
                        if let Some(updated) = self.store.set_extraction_image(
                            record.id,
                            Some(&saved_path.to_string_lossy()),
                            record.image_sha256.as_deref(),
                        )? {
                            record = updated;
                        }
                    }
                    Err(_) => {
                        // Saving OCR text should still work even if the image is gone.
                    }
                }
            }
        }
        Ok(record)
    }

    pub fn delete_extraction(&self, extraction_id: i64) -> Result<i64, LarpyError> {
        let record = self.require_extraction(extraction_id)?;
        let deleted = self.store.delete_extraction(record.id)?;
        let Some(deleted) = deleted else {
            return Err(LarpyError::ExtractionNotFound(format!(
                "Saved page #{} was not found.",
                record.id
            )));
        };
        self.captures.discard(&deleted.capture_id);
        if let Some(saved_path) = &deleted.image_path {
            self.captures.discard_saved_path(saved_path);
        }
        Ok(deleted.id)
    }

    pub fn cleanup_temp(&self) -> usize {
        self.captures.cleanup_temp()
    }

    pub fn build_turn(
        &self,
        extraction_id: i64,
        mode: ReaderMode,
        question: Option<&str>,
    ) -> Result<(String, MessageSource), LarpyError> {
        let record = self.require_extraction(extraction_id)?;
        let content = record.markdown.trim();
        if content.is_empty() {
            return Err(LarpyError::InvalidInput(
                "Run OCR or type extracted text before sending this page to the model.".into(),
            ));
        }
        let clean_question = question.map(str::trim).filter(|q| !q.is_empty());
        if mode == ReaderMode::Ask && clean_question.is_none() {
            return Err(LarpyError::InvalidInput(
                "Enter a question about this page.".into(),
            ));
        }
        let final_content = match (mode, clean_question) {
            (ReaderMode::Ask, Some(question)) => {
                format!("{content}\n\n---\n\nUser question about this page:\n{question}")
            }
            _ => content.to_string(),
        };
        let source = MessageSource::new(
            format!("extraction:{}", mode.key()),
            record.source_label.clone(),
            Some(record.id),
        );
        Ok((final_content, source))
    }

    pub fn warnings_for(&self, extraction_id: i64) -> Result<Vec<ExtractionWarning>, LarpyError> {
        Ok(self.require_extraction(extraction_id)?.warnings)
    }
}
