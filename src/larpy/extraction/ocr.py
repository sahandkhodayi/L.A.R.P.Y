"""Local CPU OCR engine integration and extraction orchestration.

Pix2Text is an optional dependency (``pip install -e ".[ocr]"``). It is imported
lazily so the rest of L.A.R.P.Y. works without installing CPU inference packages.
Recognition runs locally; no captured image is uploaded by this module. Pix2Text
itself may download model weights on first initialization unless they are already
cached locally (which requires network access but does not upload the image).
"""

from __future__ import annotations

import asyncio
import importlib.util
import threading
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Protocol

from larpy.errors import OcrError, OcrTimeoutError, OcrUnavailableError
from larpy.extraction.formatter import DEFAULT_LOW_CONFIDENCE, format_ocr_blocks
from larpy.extraction.models import ExtractionBlock, ExtractionWarning

DEFAULT_OCR_TIMEOUT = 180.0
_PIX2TEXT_INSTALL_HINT = 'Install the optional local OCR extra: pip install -e ".[ocr]"'


class OcrEngine(Protocol):
    """Synchronous local OCR backend returning Pix2Text-style raw blocks."""

    @property
    def name(self) -> str: ...

    @property
    def version(self) -> str | None: ...

    def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]: ...


@dataclass(frozen=True, slots=True)
class ExtractionOutcome:
    """Formatted OCR output plus engine metadata."""

    markdown: str
    blocks: tuple[ExtractionBlock, ...]
    warnings: tuple[ExtractionWarning, ...]
    engine_name: str
    engine_version: str | None
    min_confidence: float | None
    uncertain_count: int


class Pix2TextEngine:
    """Lazy, CPU-only Pix2Text adapter.

    Model construction is deferred until the first recognition call so startup
    and ordinary chat never pay the import/model-loading cost.
    """

    def __init__(self, *, engine: Any | None = None) -> None:
        self._engine = engine
        self._lock = threading.Lock()
        self._version: str | None = None

    @property
    def name(self) -> str:
        return "pix2text"

    @property
    def version(self) -> str | None:
        if self._version is None:
            try:
                from importlib.metadata import version

                self._version = version("pix2text")
            except Exception:
                self._version = None
        return self._version

    def _ensure_engine(self) -> Any:
        if self._engine is not None:
            return self._engine
        try:
            from pix2text import Pix2Text  # type: ignore[import-not-found]
        except ImportError as exc:
            raise OcrUnavailableError(
                f"Local OCR engine Pix2Text is not installed. {_PIX2TEXT_INSTALL_HINT}"
            ) from exc
        except Exception as exc:  # pragma: no cover - broken optional install
            raise OcrUnavailableError(
                f"Local OCR engine Pix2Text could not be imported: {type(exc).__name__}. "
                f"{_PIX2TEXT_INSTALL_HINT}"
            ) from exc
        try:
            # device="cpu" keeps OCR usable without CUDA. Tables are disabled
            # because the Reader focuses on text + mathematical formulas.
            self._engine = Pix2Text.from_config(
                enable_formula=True,
                enable_table=False,
                device="cpu",
            )
        except Exception as exc:
            raise OcrError(
                f"Local OCR engine failed to initialize ({type(exc).__name__}). "
                "Check that the OCR models are available locally and try again."
            ) from exc
        return self._engine

    def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
        with self._lock:
            engine = self._ensure_engine()
            try:
                result = engine.recognize(
                    str(image_path),
                    file_type="text_formula",
                    return_text=False,
                )
            except OcrError:
                raise
            except Exception as exc:
                raise OcrError(
                    f"Local OCR failed while processing the image ({type(exc).__name__})."
                ) from exc
        if isinstance(result, Mapping):
            return [result]
        if not isinstance(result, list):
            raise OcrError("Local OCR returned an unexpected result format.")
        return [block for block in result if isinstance(block, Mapping)]


def ocr_availability() -> tuple[bool, str | None]:
    """Return ``(available, reason)`` without importing heavy OCR modules."""
    if importlib.util.find_spec("pix2text") is not None:
        return True, None
    return False, f"Pix2Text is not installed. {_PIX2TEXT_INSTALL_HINT}"


class OcrService:
    """Runs a local OCR engine off the event loop and formats extracted blocks."""

    def __init__(
        self,
        engine: OcrEngine,
        *,
        timeout: float = DEFAULT_OCR_TIMEOUT,
        low_confidence_threshold: float = DEFAULT_LOW_CONFIDENCE,
    ) -> None:
        if timeout <= 0:
            raise ValueError("OCR timeout must be greater than zero.")
        self._engine = engine
        self._timeout = timeout
        self._low_confidence_threshold = low_confidence_threshold

    @property
    def engine_name(self) -> str:
        return self._engine.name

    @property
    def engine_version(self) -> str | None:
        return self._engine.version

    def availability(self) -> tuple[bool, str | None]:
        """Report whether the configured engine is usable without loading models."""
        if isinstance(self._engine, Pix2TextEngine):
            return ocr_availability()
        return True, None

    async def extract(self, image_path: Path) -> ExtractionOutcome:
        path = Path(image_path)
        if not await asyncio.to_thread(path.is_file):
            raise OcrError("The image for OCR is no longer available. Capture or import it again.")
        try:
            raw_blocks = await asyncio.wait_for(
                asyncio.to_thread(self._engine.recognize, path),
                timeout=self._timeout,
            )
        except TimeoutError as exc:
            raise OcrTimeoutError(
                f"Local OCR timed out after {self._timeout:g} seconds. Try a smaller image or "
                "increase the OCR timeout."
            ) from exc
        except OcrError:
            raise
        except Exception as exc:
            raise OcrError(
                f"Local OCR failed ({type(exc).__name__}). Check the image and OCR installation."
            ) from exc
        formatted = format_ocr_blocks(
            raw_blocks,
            low_confidence_threshold=self._low_confidence_threshold,
        )
        if not formatted.markdown.strip():
            raise OcrError("No readable text or mathematical formulas were recognized.")
        return ExtractionOutcome(
            markdown=formatted.markdown,
            blocks=formatted.blocks,
            warnings=formatted.warnings,
            engine_name=self._engine.name,
            engine_version=self._engine.version,
            min_confidence=formatted.min_confidence,
            uncertain_count=formatted.uncertain_count,
        )


def create_ocr_service(engine: OcrEngine | None = None) -> OcrService:
    """Create the default local OCR service (Pix2Text unless injected)."""
    return OcrService(engine if engine is not None else Pix2TextEngine())
