"""Convert structured OCR blocks into Markdown with preserved LaTeX and warnings."""

from __future__ import annotations

import math
import numbers
import re
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Any

from larpy.extraction.models import ExtractionBlock, ExtractionWarning

DEFAULT_LOW_CONFIDENCE = 0.6


@dataclass(frozen=True, slots=True)
class FormattedExtraction:
    markdown: str
    blocks: tuple[ExtractionBlock, ...]
    warnings: tuple[ExtractionWarning, ...]
    low_confidence_threshold: float
    min_confidence: float | None
    uncertain_count: int


def _safe_float(value: Any) -> float | None:
    if isinstance(value, bool) or not isinstance(value, numbers.Real):
        return None
    number = float(value)
    if not math.isfinite(number):
        return None
    return max(0.0, min(1.0, number))


def _as_plain(value: Any) -> Any:
    """Convert numpy/Pix2Text scalar/array values into plain Python containers."""
    if hasattr(value, "tolist"):
        try:
            return value.tolist()
        except Exception:
            return value
    return value


def _bbox_from_position(position: Any) -> tuple[float, float, float, float] | None:
    position = _as_plain(position)
    if not isinstance(position, (list, tuple)) or not position:
        return None
    xs: list[float] = []
    ys: list[float] = []
    for point in position:
        if isinstance(point, (list, tuple)) and len(point) >= 2:
            try:
                xs.append(float(point[0]))
                ys.append(float(point[1]))
            except (TypeError, ValueError):
                continue
    if not xs or not ys:
        return None
    return (min(xs), min(ys), max(xs), max(ys))


def _snippet(text: str, limit: int = 80) -> str:
    compact = " ".join(text.split())
    if len(compact) <= limit:
        return compact
    return compact[: limit - 1].rstrip() + "…"


def normalize_ocr_blocks(raw_blocks: Sequence[Mapping[str, Any]]) -> tuple[ExtractionBlock, ...]:
    """Map Pix2Text-style raw block dictionaries into typed extraction blocks."""
    blocks: list[ExtractionBlock] = []
    for raw in raw_blocks:
        if not isinstance(raw, Mapping):
            continue
        raw_type = str(_as_plain(raw.get("type", "unknown"))).strip().lower()
        raw_text = _as_plain(raw.get("text", ""))
        text = str(raw_text or "").strip()
        line_raw = _as_plain(raw.get("line_number"))
        line_number = (
            int(line_raw)
            if isinstance(line_raw, numbers.Integral) and not isinstance(line_raw, bool)
            else None
        )
        confidence = _safe_float(raw.get("score"))
        bbox = _bbox_from_position(raw.get("position"))
        if raw_type == "text":
            kind = "text"
            latex = None
        elif raw_type == "embedding":
            kind = "inline_formula"
            latex = text
        elif raw_type == "isolated":
            kind = "display_formula"
            latex = text
        else:
            kind = "unknown"
            latex = text if raw_type in ("formula", "embed") else None
        blocks.append(
            ExtractionBlock(
                order=len(blocks),
                line_number=line_number,
                kind=kind,
                text=text,
                latex=latex,
                confidence=confidence,
                bbox=bbox,
            )
        )
    return tuple(blocks)


def _escape_text_for_markdown(text: str) -> str:
    # Literal dollar signs in recognized prose would otherwise open OCR-injected math.
    return text.replace("$", "\\$")


def _append_inline_piece(current: str, piece: str) -> str:
    if not piece:
        return current
    if not current:
        return piece
    if piece[0] in ",.;:!?)]}%":
        return current + piece
    if current.endswith((" ", "\n", "(", "[", "{", "$")):
        return current + piece
    return current + " " + piece


@dataclass(slots=True)
class _LineGroup:
    line_number: int | None
    blocks: list[ExtractionBlock]


_LIST_LINE_RE = re.compile(r"^\s*(?:[-*+]|\d+[.)])\s+")
_HEADING_LINE_RE = re.compile(r"^\s{0,3}#{1,6}\s+")
_QUOTE_LINE_RE = re.compile(r"^\s{0,3}>\s?")


def _line_style(line: str) -> str:
    if _LIST_LINE_RE.match(line):
        return "list"
    if _HEADING_LINE_RE.match(line):
        return "heading"
    if _QUOTE_LINE_RE.match(line):
        return "quote"
    return "text"


def _group_lines(blocks: Sequence[ExtractionBlock]) -> list[_LineGroup]:
    groups: list[_LineGroup] = []
    current: _LineGroup | None = None
    for block in blocks:
        if not block.text and block.kind != "text":
            continue
        if current is None:
            current = _LineGroup(block.line_number, [block])
            groups.append(current)
            continue
        if (
            block.line_number is not None
            and current.line_number is not None
            and block.line_number == current.line_number
        ):
            current.blocks.append(block)
        else:
            current = _LineGroup(block.line_number, [block])
            groups.append(current)
    return groups


def format_ocr_blocks(
    raw_blocks: Sequence[Mapping[str, Any]],
    *,
    low_confidence_threshold: float = DEFAULT_LOW_CONFIDENCE,
) -> FormattedExtraction:
    """Build Markdown + warnings from ordered OCR blocks.

    Reading order follows Pix2Text's block ordering and ``line_number`` values.
    Inline formulas are wrapped in ``$...$``, display formulas become ``$$`` blocks,
    and low-confidence regions produce structured warnings instead of being hidden.
    """
    blocks = normalize_ocr_blocks(raw_blocks)
    warnings: list[ExtractionWarning] = []
    confidences: list[float] = []

    for block in blocks:
        if block.confidence is not None:
            confidences.append(block.confidence)
            if block.confidence < low_confidence_threshold and block.text:
                warnings.append(
                    ExtractionWarning(
                        kind="low_confidence",
                        message=(
                            f"Low OCR confidence ({block.confidence:.2f}) — review this "
                            f"{'formula' if block.latex is not None else 'text'}."
                        ),
                        order=block.order,
                        line_number=block.line_number,
                        confidence=block.confidence,
                        snippet=_snippet(block.text),
                    )
                )
        if block.kind == "unknown" and block.text:
            warnings.append(
                ExtractionWarning(
                    kind="unknown_block",
                    message="Unrecognized block type — verify this region manually.",
                    order=block.order,
                    line_number=block.line_number,
                    confidence=block.confidence,
                    snippet=_snippet(block.text),
                )
            )

    paragraphs: list[str] = []
    current_paragraph_lines: list[str] = []
    paragraph_style = "text"

    def flush_paragraph() -> None:
        nonlocal paragraph_style
        if not current_paragraph_lines:
            paragraph_style = "text"
            return
        if paragraph_style == "list":
            merged = "\n".join(current_paragraph_lines)
        else:
            merged = ""
            for line in current_paragraph_lines:
                if not merged:
                    merged = line
                elif merged.endswith("-") and line[:1].islower():
                    merged = merged[:-1] + line
                else:
                    merged = merged + " " + line
        if merged.strip():
            paragraphs.append(merged.strip())
        current_paragraph_lines.clear()
        paragraph_style = "text"

    groups = _group_lines(blocks)
    previous_line_box: tuple[float, float, float, float] | None = None
    for group in groups:
        significant = [b for b in group.blocks if b.text]
        if not significant:
            continue
        display_blocks = [b for b in significant if b.kind == "display_formula"]
        if display_blocks and len(display_blocks) == len(significant):
            flush_paragraph()
            previous_line_box = None
            for block in display_blocks:
                latex = (block.latex or block.text).strip().strip("$").strip()
                if latex:
                    paragraphs.append(f"$$\n{latex}\n$$")
            continue

        # Build one visual line from text + inline formula pieces.
        line = ""
        line_box_parts: list[tuple[float, float, float, float]] = []
        for block in significant:
            if block.bbox is not None:
                line_box_parts.append(block.bbox)
            if block.kind == "display_formula":
                # Mixed display formula on a line: flush and emit separately.
                flush_paragraph()
                previous_line_box = None
                latex = (block.latex or block.text).strip().strip("$").strip()
                if latex:
                    paragraphs.append(f"$$\n{latex}\n$$")
                continue
            if block.kind == "inline_formula":
                latex = (block.latex or block.text).strip()
                if latex:
                    line = _append_inline_piece(line, f"${latex}$")
            elif block.kind == "unknown":
                line = _append_inline_piece(line, _escape_text_for_markdown(block.text))
            else:
                line = _append_inline_piece(line, _escape_text_for_markdown(block.text))

        if not line.strip():
            continue
        line_box: tuple[float, float, float, float] | None = None
        if line_box_parts:
            line_box = (
                min(box[0] for box in line_box_parts),
                min(box[1] for box in line_box_parts),
                max(box[2] for box in line_box_parts),
                max(box[3] for box in line_box_parts),
            )
        style = _line_style(line)
        vertical_break = False
        if previous_line_box is not None and line_box is not None:
            previous_height = max(1.0, previous_line_box[3] - previous_line_box[1])
            vertical_gap = line_box[1] - previous_line_box[3]
            if vertical_gap > max(10.0, previous_height * 0.75):
                vertical_break = True
        if vertical_break:
            flush_paragraph()
        if style == "list":
            if paragraph_style != "list":
                flush_paragraph()
            paragraph_style = "list"
            current_paragraph_lines.append(line.strip())
        elif style in ("heading", "quote"):
            flush_paragraph()
            paragraphs.append(line.strip())
        else:
            if paragraph_style != "text":
                flush_paragraph()
            paragraph_style = "text"
            current_paragraph_lines.append(line.strip())
            previous_line_box = line_box
            continue
        previous_line_box = None

    flush_paragraph()
    markdown = "\n\n".join(paragraphs).strip()
    return FormattedExtraction(
        markdown=markdown,
        blocks=blocks,
        warnings=tuple(warnings),
        low_confidence_threshold=low_confidence_threshold,
        min_confidence=min(confidences) if confidences else None,
        uncertain_count=sum(1 for w in warnings if w.kind == "low_confidence"),
    )
