"""OCR extraction models, formatting and preview helpers."""

from __future__ import annotations

from larpy.extraction.formatter import FormattedExtraction, format_ocr_blocks
from larpy.extraction.models import (
    ExtractionBlock,
    ExtractionRecord,
    ExtractionStatus,
    ExtractionWarning,
)
from larpy.extraction.ocr import (
    ExtractionOutcome,
    OcrEngine,
    OcrService,
    Pix2TextEngine,
    create_ocr_service,
    ocr_availability,
)
from larpy.extraction.preview import (
    READER_MODE_LABELS,
    READER_MODES,
    normalize_reader_mode,
    wrap_extraction_for_provider,
)

__all__ = [
    "ExtractionBlock",
    "ExtractionOutcome",
    "ExtractionRecord",
    "ExtractionStatus",
    "ExtractionWarning",
    "FormattedExtraction",
    "OcrEngine",
    "OcrService",
    "Pix2TextEngine",
    "READER_MODE_LABELS",
    "READER_MODES",
    "create_ocr_service",
    "format_ocr_blocks",
    "normalize_reader_mode",
    "ocr_availability",
    "wrap_extraction_for_provider",
]
