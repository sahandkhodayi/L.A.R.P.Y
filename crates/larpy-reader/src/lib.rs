//! Reader workflow: local capture/import, OCR worker, math formatting, saved pages.

pub mod capture;
pub mod formatter;
pub mod math;
pub mod ocr;
pub mod service;

pub use capture::{
    format_source_label, sha256_hex, Captures, PreviewImage, MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS,
};
pub use formatter::{format_blocks, format_ocr_blocks, normalize_ocr_blocks, FormattedExtraction};
pub use math::{latex_to_unicode, render_markdown_with_math};
pub use ocr::{
    format_ocr_outcome, OcrAvailability, OcrEngine, OcrOutcome, PythonPix2TextWorker, RawOcrOutput,
};
pub use service::{ReaderCapabilities, ReaderService};
