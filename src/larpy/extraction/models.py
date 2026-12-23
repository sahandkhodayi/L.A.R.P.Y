"""Typed models for local OCR extractions and saved reading history."""

from __future__ import annotations

import numbers
from dataclasses import dataclass, field
from datetime import datetime
from enum import StrEnum
from typing import Any


class ExtractionStatus(StrEnum):
    CAPTURED = "captured"
    READY = "ready"
    FAILED = "failed"
    SENT = "sent"


@dataclass(frozen=True, slots=True)
class ExtractionBlock:
    """One recognized text/formula block in reading order."""

    order: int
    line_number: int | None
    kind: str  # "text", "inline_formula", "display_formula", "unknown"
    text: str
    latex: str | None = None
    confidence: float | None = None
    bbox: tuple[float, float, float, float] | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "order": self.order,
            "line_number": self.line_number,
            "kind": self.kind,
            "text": self.text,
            "latex": self.latex,
            "confidence": self.confidence,
            "bbox": list(self.bbox) if self.bbox is not None else None,
        }

    @classmethod
    def from_dict(cls, payload: dict[str, Any]) -> ExtractionBlock:
        bbox_raw = payload.get("bbox")
        bbox: tuple[float, float, float, float] | None = None
        if isinstance(bbox_raw, (list, tuple)) and len(bbox_raw) == 4:
            try:
                bbox = (
                    float(bbox_raw[0]),
                    float(bbox_raw[1]),
                    float(bbox_raw[2]),
                    float(bbox_raw[3]),
                )
            except (TypeError, ValueError):
                bbox = None
        line_raw = payload.get("line_number")
        line_number = (
            int(line_raw)
            if isinstance(line_raw, numbers.Integral) and not isinstance(line_raw, bool)
            else None
        )
        confidence_raw = payload.get("confidence")
        confidence = (
            float(confidence_raw)
            if isinstance(confidence_raw, numbers.Real) and not isinstance(confidence_raw, bool)
            else None
        )
        return cls(
            order=int(payload.get("order", 0)),
            line_number=line_number,
            kind=str(payload.get("kind", "unknown")),
            text=str(payload.get("text", "")),
            latex=payload.get("latex") if isinstance(payload.get("latex"), str) else None,
            confidence=confidence,
            bbox=bbox,
        )


@dataclass(frozen=True, slots=True)
class ExtractionWarning:
    """A user-visible uncertainty or OCR warning (for example low confidence)."""

    kind: str
    message: str
    order: int | None = None
    line_number: int | None = None
    confidence: float | None = None
    snippet: str = ""

    def to_dict(self) -> dict[str, Any]:
        return {
            "kind": self.kind,
            "message": self.message,
            "order": self.order,
            "line_number": self.line_number,
            "confidence": self.confidence,
            "snippet": self.snippet,
        }

    @classmethod
    def from_dict(cls, payload: dict[str, Any]) -> ExtractionWarning:
        confidence_raw = payload.get("confidence")
        confidence = (
            float(confidence_raw)
            if isinstance(confidence_raw, numbers.Real) and not isinstance(confidence_raw, bool)
            else None
        )
        order_raw = payload.get("order")
        line_raw = payload.get("line_number")
        return cls(
            kind=str(payload.get("kind", "warning")),
            message=str(payload.get("message", "")),
            order=int(order_raw)
            if isinstance(order_raw, numbers.Integral) and not isinstance(order_raw, bool)
            else None,
            line_number=int(line_raw)
            if isinstance(line_raw, numbers.Integral) and not isinstance(line_raw, bool)
            else None,
            confidence=confidence,
            snippet=str(payload.get("snippet", "")),
        )


@dataclass(frozen=True, slots=True)
class ExtractionRecord:
    """Persisted extraction/reading record."""

    id: int
    capture_id: str
    conversation_id: int | None
    message_id: int | None
    created_at: datetime
    updated_at: datetime
    captured_at: datetime
    source_kind: str
    source_label: str
    markdown: str
    status: str
    ocr_engine: str
    ocr_version: str | None
    image_path: str | None
    image_sha256: str | None
    width: int | None
    height: int | None
    blocks: tuple[ExtractionBlock, ...] = ()
    warnings: tuple[ExtractionWarning, ...] = field(default_factory=tuple)

    def to_dict(self, *, image_data_url: str | None = None) -> dict[str, Any]:
        return {
            "id": self.id,
            "capture_id": self.capture_id,
            "conversation_id": self.conversation_id,
            "message_id": self.message_id,
            "created_at": self.created_at.isoformat(),
            "updated_at": self.updated_at.isoformat(),
            "captured_at": self.captured_at.isoformat(),
            "source_kind": self.source_kind,
            "source_label": self.source_label,
            "markdown": self.markdown,
            "status": self.status,
            "ocr_engine": self.ocr_engine,
            "ocr_version": self.ocr_version,
            "has_image": bool(self.image_path),
            "image_data_url": image_data_url,
            "width": self.width,
            "height": self.height,
            "blocks": [block.to_dict() for block in self.blocks],
            "warnings": [warning.to_dict() for warning in self.warnings],
        }
