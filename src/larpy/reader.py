"""Image capture/import, local preview, and persistence for chat attachments.

This module keeps capture state transitions out of the desktop controller. The
screenshot-to-chat path preserves the original image and does not invoke OCR or
convert screenshot pixels into text.
"""

from __future__ import annotations

import asyncio
from pathlib import Path
from typing import Any

from larpy.capture.base import CaptureResult
from larpy.capture.manager import CaptureManager
from larpy.errors import (
    CaptureError,
    ExtractionNotFoundError,
    InvalidInputError,
    OcrError,
)
from larpy.extraction.models import ExtractionRecord
from larpy.extraction.ocr import OcrService
from larpy.extraction.preview import extraction_summary_to_dict, extraction_to_response
from larpy.storage.base import ConversationStore


def _coerce_extraction_id(value: Any) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        raise InvalidInputError("Extraction id must be an integer.")
    return value


class ReaderService:
    """Owns local Reader operations backed by SQLite and CaptureManager."""

    def __init__(
        self,
        *,
        store: ConversationStore,
        capture_manager: CaptureManager,
        ocr_service: OcrService,
    ) -> None:
        self._store = store
        self._captures = capture_manager
        self._ocr = ocr_service

    # ------------------------------------------------------------------
    # Introspection / serialization
    # ------------------------------------------------------------------

    def capabilities(self) -> dict[str, Any]:
        capture_caps = self._captures.capabilities().to_dict()
        available, reason = self._ocr.availability()
        return {
            "capture": capture_caps,
            "ocr": {
                "available": available,
                "engine": self._ocr.engine_name,
                "version": self._ocr.engine_version,
                "reason": reason,
            },
        }

    def state(self) -> dict[str, Any]:
        return {
            **self.capabilities(),
            "extractions": [extraction_summary_to_dict(record) for record in self._list(50)],
        }

    def _list(self, limit: int) -> list[ExtractionRecord]:
        return self._store.list_extractions(limit=limit)

    def _image_data_url(self, record: ExtractionRecord) -> str | None:
        try:
            if record.image_path:
                return self._captures.preview_data_url_for_saved_path(Path(record.image_path))
            if self._captures.temp_path(record.capture_id) is not None:
                return self._captures.preview_data_url(record.capture_id)
        except (CaptureError, OSError):
            return None
        return None

    def _serialize(self, record: ExtractionRecord) -> dict[str, Any]:
        return extraction_to_response(record, image_data_url=self._image_data_url(record))

    def _require_record(self, extraction_id: Any) -> ExtractionRecord:
        identifier = _coerce_extraction_id(extraction_id)
        record = self._store.get_extraction(identifier)
        if record is None:
            raise ExtractionNotFoundError(f"Saved page #{identifier} was not found.")
        return record

    # ------------------------------------------------------------------
    # Capture / import (local only; no upload)
    # ------------------------------------------------------------------

    def _record_capture(self, capture: CaptureResult) -> dict[str, Any]:
        record = self._store.create_extraction(
            capture_id=capture.capture_id,
            captured_at=capture.captured_at,
            source_kind=capture.source_kind,
            source_label=capture.source_label,
            image_sha256=capture.sha256,
            width=capture.width,
            height=capture.height,
        )
        return self._serialize(record)

    def capture_page(self, *, prefer_region: bool = True) -> dict[str, Any] | None:
        """Capture a user-selected region (explicit user action); None means cancelled."""
        capture = self._captures.capture_page(prefer_region=prefer_region)
        if capture is None:
            return None
        return self._record_capture(capture)

    def capture_fullscreen(self) -> dict[str, Any]:
        capture = self._captures.capture_fullscreen()
        return self._record_capture(capture)

    def import_file(self, path: Path) -> dict[str, Any]:
        capture = self._captures.import_file(Path(path))
        return self._record_capture(capture)

    def import_data_url(
        self,
        data_url: str,
        *,
        filename: str | None = None,
        source_kind: str = "image_file",
    ) -> dict[str, Any]:
        capture = self._captures.import_data_url(
            data_url, filename=filename, source_kind=source_kind
        )
        return self._record_capture(capture)

    # ------------------------------------------------------------------
    # OCR / editing / saving
    # ------------------------------------------------------------------

    async def run_ocr(self, extraction_id: Any) -> dict[str, Any]:
        record = self._require_record(extraction_id)
        image_path: Path | None = None
        if record.image_path:
            candidate = Path(record.image_path)
            if await asyncio.to_thread(candidate.is_file):
                image_path = candidate
        if image_path is None:
            image_path = self._captures.temp_path(record.capture_id)
        if image_path is None:
            raise CaptureError(
                "The captured image is no longer available. Capture or import it again."
            )
        try:
            outcome = await self._ocr.extract(image_path)
        except OcrError:
            # Keep the image/preview so the user can retry or edit manually.
            self._store.set_extraction_status(record.id, "failed")
            raise
        updated = self._store.update_extraction_result(
            record.id,
            markdown=outcome.markdown,
            blocks=outcome.blocks,
            warnings=outcome.warnings,
            ocr_engine=outcome.engine_name,
            ocr_version=outcome.engine_version,
            status="ready",
        )
        if updated is None:
            raise ExtractionNotFoundError(f"Saved page #{record.id} was not found.")
        return self._serialize(updated)

    def cancel_ocr(self) -> None:
        """Cancel an active isolated OCR process without touching the SQLite store."""
        self._ocr.cancel()

    def update_markdown(self, extraction_id: Any, markdown: Any) -> dict[str, Any]:
        if not isinstance(markdown, str):
            raise InvalidInputError("Extracted text must be text.")
        record = self._require_record(extraction_id)
        updated = self._store.update_extraction_markdown(record.id, markdown)
        if updated is None:
            raise ExtractionNotFoundError(f"Saved page #{record.id} was not found.")
        return self._serialize(updated)

    def save_page(self, extraction_id: Any, *, markdown: Any | None = None) -> dict[str, Any]:
        record = self._require_record(extraction_id)
        if markdown is not None:
            if not isinstance(markdown, str):
                raise InvalidInputError("Extracted text must be text.")
            updated = self._store.update_extraction_markdown(record.id, markdown)
            if updated is None:
                raise ExtractionNotFoundError(f"Saved page #{record.id} was not found.")
            record = updated
        if not record.image_path:
            try:
                saved_path = self._captures.persist(record.capture_id)
            except CaptureError:
                # The image may already be gone; saving the OCR text still works.
                saved_path = None
            if saved_path is not None:
                updated = self._store.set_extraction_image(
                    record.id,
                    image_path=str(saved_path),
                    image_sha256=record.image_sha256,
                )
                if updated is not None:
                    record = updated
        return self._serialize(record)

    def prepare_image_for_chat(self, extraction_id: Any) -> ExtractionRecord:
        """Persist the original capture so a chat message can safely reference it."""
        record = self._require_record(extraction_id)
        if not record.image_path:
            try:
                saved_path = self._captures.persist(record.capture_id)
            except CaptureError as exc:
                raise CaptureError(
                    "The captured image is no longer available. Capture it again before sending."
                ) from exc
            updated = self._store.set_extraction_image(
                record.id,
                image_path=str(saved_path),
                image_sha256=record.image_sha256,
            )
            if updated is None:
                raise ExtractionNotFoundError(f"Saved image #{record.id} was not found.")
            record = updated
        image_path = Path(record.image_path)
        if not image_path.is_file():
            raise CaptureError(
                "The saved screenshot file is missing. Capture it again before sending."
            )
        return record

    def get_extraction(self, extraction_id: Any) -> dict[str, Any]:
        return self._serialize(self._require_record(extraction_id))

    def list_extractions(self, limit: int = 50) -> list[dict[str, Any]]:
        return [extraction_summary_to_dict(record) for record in self._list(limit)]

    def delete_extraction(self, extraction_id: Any) -> dict[str, Any]:
        record = self._require_record(extraction_id)
        deleted = self._store.delete_extraction(record.id)
        if deleted is None:
            raise ExtractionNotFoundError(f"Saved page #{record.id} was not found.")
        self._captures.discard(record.capture_id)
        if record.image_path:
            self._captures.discard_saved_path(record.image_path)
        return {"deleted": record.id, "state": self.state()}

    def cleanup_temp(self) -> int:
        return self._captures.cleanup_temp()

    def require_extraction(self, extraction_id: Any) -> ExtractionRecord:
        """Return a validated extraction record (used for sending to chat)."""
        return self._require_record(extraction_id)


__all__ = ["ReaderService"]
