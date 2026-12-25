use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use larpy_core::memory::MemoryStore;
use larpy_core::models::{ExtractionBlock, ExtractionStatus, ReaderMode};
use larpy_core::store::LarpyStore;
use larpy_core::LarpyError;
use larpy_reader::capture::{preview_png_from_bytes, validate_image_bytes, Captures};
use larpy_reader::formatter::{format_blocks, format_ocr_blocks, normalize_ocr_blocks};
use larpy_reader::math::{latex_to_unicode, render_markdown_with_math};
use larpy_reader::ocr::{
    format_ocr_outcome, OcrAvailability, OcrEngine, PythonPix2TextWorker, RawOcrOutput,
};
use larpy_reader::service::ReaderService;
use serde_json::json;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "larpy-reader-{}-{}-{}",
        name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tiny_png() -> Vec<u8> {
    let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 3, Rgb([20, 140, 120])));
    let mut buffer = Cursor::new(Vec::new());
    image.write_to(&mut buffer, ImageFormat::Png).unwrap();
    buffer.into_inner()
}

struct MockOcr {
    result: Result<RawOcrOutput, LarpyError>,
    available: bool,
}

#[async_trait::async_trait]
impl OcrEngine for MockOcr {
    fn availability(&self) -> OcrAvailability {
        OcrAvailability {
            available: self.available,
            engine: "mock-ocr".into(),
            version: Some("1.0".into()),
            reason: (!self.available).then(|| "Mock OCR unavailable".to_string()),
            install_hint: None,
        }
    }

    async fn recognize(&self, _image_path: &std::path::Path) -> Result<RawOcrOutput, LarpyError> {
        self.result.clone()
    }
}

#[test]
fn formatter_preserves_text_formulas_order_warnings_and_headings() {
    let raw = vec![
        json!({"type": "text", "text": "Chapter 1: Motion", "line_number": 1, "score": 0.99, "position": [[10, 10], [200, 30]]}),
        json!({"type": "text", "text": "The energy is", "line_number": 2, "score": 0.98, "position": [[10, 50], [120, 70]]}),
        json!({"type": "embedding", "text": "E = mc^2", "line_number": 2, "score": 0.41, "position": [[130, 50], [200, 70]]}),
        json!({"type": "text", "text": "where c is speed of light.", "line_number": 3, "score": 0.97, "position": [[10, 90], [300, 110]]}),
        json!({"type": "isolated", "text": "a^2 + b^2 = c^2", "line_number": 4, "score": 0.95, "position": [[10, 150], [250, 180]]}),
        json!({"type": "text", "text": "- first item", "line_number": 5, "score": 0.99}),
        json!({"type": "text", "text": "- second item", "line_number": 6, "score": 0.99}),
        json!({"type": "mystery", "text": "???", "line_number": 7, "score": 0.2}),
    ];
    let formatted = format_ocr_blocks(&raw, 0.6);
    assert!(
        formatted.markdown.contains("# Chapter 1: Motion")
            || formatted.markdown.contains("Chapter 1: Motion")
    );
    assert!(
        formatted
            .markdown
            .contains("The energy is $E = mc^2$ where c is speed of light.")
            || formatted.markdown.contains("The energy is $E = mc^2$")
            || formatted.markdown.contains("$E = mc^2$")
    );
    assert!(formatted.markdown.contains("$$\na^2 + b^2 = c^2\n$$"));
    assert!(formatted.markdown.contains("- first item\n- second item"));
    assert_eq!(formatted.blocks.len(), 8);
    assert!(formatted
        .warnings
        .iter()
        .any(|w| w.kind == "low_confidence" && w.message.contains("formula")));
    assert!(formatted.warnings.iter().any(|w| w.kind == "unknown_block"));
    assert_eq!(formatted.uncertain_count, 2);
    assert_eq!(formatted.min_confidence, Some(0.2));
}

#[test]
fn formatter_groups_lines_hyphenation_and_escapes_dollar_text() {
    let blocks = vec![
        ExtractionBlock {
            order: 0,
            line_number: Some(1),
            kind: "text".into(),
            text: "This is a hyphen-".into(),
            latex: None,
            confidence: Some(0.9),
            bbox: None,
        },
        ExtractionBlock {
            order: 1,
            line_number: Some(2),
            kind: "text".into(),
            text: "ated word and $5 price".into(),
            latex: None,
            confidence: Some(0.9),
            bbox: None,
        },
        ExtractionBlock {
            order: 2,
            line_number: Some(3),
            kind: "display_formula".into(),
            text: "x = 1".into(),
            latex: Some("$x = 1$".into()),
            confidence: Some(0.9),
            bbox: None,
        },
    ];
    let formatted = format_blocks(blocks, 0.6);
    assert!(
        formatted
            .markdown
            .contains("hyphenated word and \\$5 price"),
        "{}",
        formatted.markdown
    );
    assert!(formatted.markdown.contains("$$\nx = 1\n$$"));
    let normalized = normalize_ocr_blocks(&[json!({"type": "formula", "text": "y=2", "score": 9})]);
    assert_eq!(normalized[0].kind, "unknown");
    assert_eq!(normalized[0].latex.as_deref(), Some("y=2"));
    assert_eq!(normalized[0].confidence, Some(1.0));
}

#[test]
fn math_formatter_handles_common_latex_for_native_preview() {
    assert_eq!(latex_to_unicode("E = mc^2"), "E = mc²");
    assert_eq!(latex_to_unicode("x_1 + x_2"), "x₁ + x₂");
    assert_eq!(latex_to_unicode("\\frac{a}{b}"), "a/b");
    assert_eq!(latex_to_unicode("\\frac{x+1}{y-2}"), "(x+1)/(y-2)");
    assert_eq!(latex_to_unicode("\\sqrt{x + 1}"), "√(x + 1)");
    assert_eq!(latex_to_unicode("\\pi r^2"), "π r²");
    assert_eq!(latex_to_unicode("\\sum_{i=1}^{n} i"), "∑ᵢ₌₁ⁿ i");
    assert_eq!(latex_to_unicode("\\alpha \\le \\beta"), "α ≤ β");
    assert_eq!(
        latex_to_unicode("\\text{speed} = \\frac{d}{t}"),
        "speed = d/t"
    );
    let rendered = render_markdown_with_math("Area is $\\pi r^2$ and \\$5.\n\n$$\\frac{a}{b}$$");
    assert!(rendered.contains("Area is π r² and $5."));
    assert!(rendered.contains("  a/b"));
}

#[test]
fn image_validation_and_preview_work_without_network() {
    let png = tiny_png();
    let meta = validate_image_bytes(&png).unwrap();
    assert_eq!(meta.format_name, "PNG");
    assert_eq!(meta.extension, "png");
    assert_eq!((meta.width, meta.height), (4, 3));
    let preview = preview_png_from_bytes(&png, 1400).unwrap();
    assert_eq!((preview.width, preview.height), (4, 3));
    assert!(!preview.png_bytes.is_empty());
    assert!(validate_image_bytes(&[]).is_err());
    assert!(validate_image_bytes(b"not an image").is_err());
    let png2 = tiny_png();
    assert!(validate_image_bytes(&png2[..png2.len() / 2]).is_err());
}

#[test]
fn capture_import_save_and_delete_manage_local_files_safely() {
    let dir = temp_dir("capture");
    let source = dir.join("page.png");
    std::fs::write(&source, tiny_png()).unwrap();
    let captures = Captures::new(dir.join("captures")).unwrap();
    let imported = captures.import_file(&source).unwrap();
    assert_eq!(imported.width, 4);
    assert_eq!(imported.height, 3);
    assert_eq!(imported.source_kind, "image_file");
    assert!(imported.source_label.contains("page.png"));
    assert!(imported.temp_path.is_file());
    assert_eq!(imported.sha256.len(), 64);
    assert_eq!(
        captures.temp_path(&imported.capture_id),
        Some(imported.temp_path.clone())
    );
    let saved = captures.saved_path_for_temp(&imported.temp_path).unwrap();
    assert!(saved.is_file());
    captures.discard(&imported.capture_id);
    assert!(!imported.temp_path.exists());

    // Saved path deletion is restricted to the captures/saved directory.
    let outside = dir.join("outside.txt");
    std::fs::write(&outside, "keep me").unwrap();
    captures.discard_saved_path(&outside.to_string_lossy());
    assert!(outside.is_file());
    captures.discard_saved_path(&saved.to_string_lossy());
    assert!(!saved.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn reader_service_import_ocr_edit_save_delete_roundtrip() {
    let dir = temp_dir("service");
    let source = dir.join("textbook.png");
    std::fs::write(&source, tiny_png()).unwrap();
    let store: Arc<dyn LarpyStore> = Arc::new(MemoryStore::new());
    let captures = Captures::new(dir.join("captures")).unwrap();
    let mock = Arc::new(MockOcr {
        result: Ok(RawOcrOutput {
            engine_name: "mock-ocr".into(),
            engine_version: Some("1.0".into()),
            raw_blocks: vec![
                json!({"type": "text", "text": "Pythagorean theorem", "line_number": 1, "score": 0.98}),
                json!({"type": "isolated", "text": "a^2 + b^2 = c^2", "line_number": 2, "score": 0.55}),
            ],
        }),
        available: true,
    });
    let service = ReaderService::new(store.clone(), captures, mock, 0.6);
    let capabilities = service.capabilities();
    assert!(capabilities.ocr.available);
    assert_eq!(capabilities.ocr.engine, "mock-ocr");

    let record = service.import_file(&source).unwrap();
    assert_eq!(record.status, ExtractionStatus::Captured.as_str());
    assert!(service.preview_for_record(&record).unwrap().is_some());

    let updated = service.run_ocr(record.id).await.unwrap();
    assert_eq!(updated.status, ExtractionStatus::Ready.as_str());
    assert_eq!(updated.ocr_engine, "mock-ocr");
    assert_eq!(updated.ocr_version.as_deref(), Some("1.0"));
    assert!(updated.markdown.contains("Pythagorean theorem"));
    assert!(updated.markdown.contains("$$\na^2 + b^2 = c^2\n$$"));
    assert_eq!(updated.warnings.len(), 1);
    assert_eq!(updated.blocks.len(), 2);

    let edited = service
        .update_markdown(record.id, "Edited notes $x^2$")
        .unwrap();
    assert_eq!(edited.markdown, "Edited notes $x^2$");
    let saved = service
        .save_page(record.id, Some("Final notes $x^2$"))
        .unwrap();
    assert_eq!(saved.markdown, "Final notes $x^2$");
    assert!(saved
        .image_path
        .as_deref()
        .map(|p| PathBuf::from(p).is_file())
        .unwrap_or(false));
    assert!(service.preview_for_record(&saved).unwrap().is_some());
    assert!(service.capture_region().is_err());

    let (content, source) = service
        .build_turn(record.id, ReaderMode::MathTutor, None)
        .unwrap();
    assert_eq!(content, "Final notes $x^2$");
    assert_eq!(source.kind, "extraction:math_tutor");
    assert_eq!(source.extraction_id, Some(record.id));
    assert!(service
        .build_turn(record.id, ReaderMode::Ask, None)
        .is_err());
    let (ask_content, _) = service
        .build_turn(record.id, ReaderMode::Ask, Some("Solve for x"))
        .unwrap();
    assert!(ask_content.contains("User question about this page:\nSolve for x"));

    let image_path = saved.image_path.clone().unwrap();
    let deleted = service.delete_extraction(record.id).unwrap();
    assert_eq!(deleted, record.id);
    assert!(!PathBuf::from(image_path).exists());
    assert!(service.list(10).unwrap().is_empty());
    assert!(matches!(
        service.require_extraction(record.id),
        Err(LarpyError::ExtractionNotFound(_))
    ));
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn reader_ocr_failure_marks_page_failed_and_reports_reason() {
    let dir = temp_dir("ocrfail");
    let source = dir.join("bad.png");
    std::fs::write(&source, tiny_png()).unwrap();
    let store: Arc<dyn LarpyStore> = Arc::new(MemoryStore::new());
    let captures = Captures::new(dir.join("captures")).unwrap();
    let mock = Arc::new(MockOcr {
        result: Err(LarpyError::Ocr("recognition failed".into())),
        available: false,
    });
    let service = ReaderService::new(store.clone(), captures, mock, 0.6);
    let record = service.import_file(&source).unwrap();
    let error = service.run_ocr(record.id).await.unwrap_err();
    assert!(error.to_string().contains("recognition failed"));
    let stored = service.require_extraction(record.id).unwrap();
    assert_eq!(stored.status, ExtractionStatus::Failed.as_str());
    assert!(!service.capabilities().ocr.available);
    assert!(service
        .build_turn(record.id, ReaderMode::Explain, None)
        .is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ocr_outcome_rejects_empty_recognition() {
    let error = format_ocr_outcome(
        RawOcrOutput {
            engine_name: "x".into(),
            engine_version: None,
            raw_blocks: vec![],
        },
        0.6,
    )
    .unwrap_err();
    assert!(error.to_string().contains("No readable text"));
}

#[test]
fn python_ocr_worker_reports_unavailable_honestly_without_python() {
    let worker = PythonPix2TextWorker::new().with_python("/definitely/not/a/python/interpreter");
    let availability = worker.availability();
    assert!(!availability.available);
    assert_eq!(availability.engine, "pix2text");
    let reason = availability.reason.unwrap_or_default();
    assert!(
        reason.contains("No usable Python interpreter") || reason.contains("not found"),
        "{reason}"
    );
    let hint = availability.install_hint.unwrap_or_default();
    assert!(hint.contains("pix2text") || hint.contains("ocr"));
}

#[tokio::test]
async fn python_ocr_worker_missing_interpreter_fails_as_unavailable() {
    let dir = temp_dir("nopython");
    let image = dir.join("page.png");
    std::fs::write(&image, tiny_png()).unwrap();
    let worker = PythonPix2TextWorker::new().with_python("/definitely/not/a/python/interpreter");
    let error = worker.recognize(&image).await.unwrap_err();
    assert!(matches!(error, LarpyError::OcrUnavailable(_)), "{error:?}");
    let missing = dir.join("missing.png");
    let error = worker.recognize(&missing).await.unwrap_err();
    assert!(matches!(error, LarpyError::Ocr(_)), "{error:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
