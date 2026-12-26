"""Tests for Reader service persistence, capture approval, and conversation context."""

from __future__ import annotations

import base64
import io
from collections.abc import Mapping, Sequence
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import pytest
from PIL import Image

from larpy.capture.base import CaptureCapabilities, RawCapture
from larpy.capture.manager import CaptureManager
from larpy.capture.store import CaptureStore
from larpy.conversation.service import ConversationService
from larpy.errors import (
    CaptureError,
    ExtractionNotFoundError,
    InvalidInputError,
    OcrError,
)
from larpy.extraction.models import ExtractionWarning
from larpy.extraction.ocr import OcrService
from larpy.models import ChatMessage, MessageSource, Role
from larpy.reader import ReaderService
from larpy.storage.sqlite import SQLiteConversationStore
from tests.conftest import FakeProvider, chunks_handler


def extraction_of(payload: dict[str, Any]) -> dict[str, Any]:
    if isinstance(payload.get("extraction"), dict):
        return payload["extraction"]
    return payload


def make_png(color: tuple[int, int, int] = (12, 34, 56), size: tuple[int, int] = (40, 30)) -> bytes:
    image = Image.new("RGB", size, color)
    buffer = io.BytesIO()
    image.save(buffer, format="PNG")
    return buffer.getvalue()


def make_data_url() -> str:
    return "data:image/png;base64," + base64.b64encode(make_png()).decode("ascii")


class FakeAdapter:
    name = "fake"

    def __init__(self, *, cancel_region: bool = False) -> None:
        self.cancel_region = cancel_region
        self.calls: list[str] = []

    def capabilities(self) -> CaptureCapabilities:
        return CaptureCapabilities(
            platform="test",
            region=True,
            fullscreen=True,
            methods=("fake-region", "fake-fullscreen"),
            notes=("Fake note.",),
        )

    def capture_fullscreen(self) -> RawCapture:
        self.calls.append("fullscreen")
        return RawCapture(
            image_bytes=make_png(),
            image_format="PNG",
            width=40,
            height=30,
            source_kind="screen_full",
            method="fake",
            captured_at=datetime(2026, 12, 23, 12, 0, tzinfo=UTC),
        )

    def capture_region(self) -> RawCapture | None:
        self.calls.append("region")
        if self.cancel_region:
            return None
        return RawCapture(
            image_bytes=make_png((1, 2, 3)),
            image_format="PNG",
            width=40,
            height=30,
            source_kind="screen_region",
            method="fake",
            captured_at=datetime(2026, 12, 23, 12, 0, tzinfo=UTC),
        )


class FakeOcrEngine:
    name = "fake-ocr"
    version = "9.9"

    def __init__(self, *, fail: Exception | None = None) -> None:
        self.fail = fail
        self.paths: list[Path] = []

    def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
        self.paths.append(image_path)
        if self.fail is not None:
            raise self.fail
        return [
            {"type": "text", "text": "Quadratic formula:", "line_number": 0, "score": 0.99},
            {
                "type": "isolated",
                "text": r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
                "line_number": 1,
                "score": 0.52,
            },
        ]


def make_reader(
    tmp_path: Path, *, engine: Exception | None = None, cancel_region: bool = False
) -> tuple[ReaderService, SQLiteConversationStore, CaptureStore, FakeOcrEngine]:
    store = SQLiteConversationStore(tmp_path / "larpy.db")
    capture_store = CaptureStore(tmp_path / "captures")
    adapter = FakeAdapter(cancel_region=cancel_region)
    manager = CaptureManager(capture_store, adapter, display_backend="Test")
    fake_engine = FakeOcrEngine(fail=engine)
    reader = ReaderService(
        store=store,
        capture_manager=manager,
        ocr_service=OcrService(fake_engine),
    )
    return reader, store, capture_store, fake_engine


async def test_reader_import_preview_ocr_edit_save_reopen_delete(tmp_path: Path) -> None:
    reader, store, capture_store, engine = make_reader(tmp_path)
    try:
        imported = reader.import_data_url(make_data_url(), filename="page.png")
        extraction = extraction_of(imported)
        assert extraction["status"] == "captured"
        assert extraction["markdown"] == ""
        assert extraction["image_data_url"].startswith("data:image/jpeg;base64,")
        assert extraction["source_label"].startswith("Imported image · page.png")
        extraction_id = extraction["id"]

        caps = reader.capabilities()
        assert caps["capture"]["image_import"] is True
        assert caps["ocr"] == {
            "available": True,
            "engine": "fake-ocr",
            "version": "9.9",
            "reason": None,
        }

        ocr = await reader.run_ocr(extraction_id)
        ocr_extraction = extraction_of(ocr)
        assert ocr_extraction["status"] == "ready"
        assert ocr_extraction["markdown"].startswith("Quadratic formula:")
        assert r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}" in ocr_extraction["markdown"]
        assert ocr_extraction["ocr_engine"] == "fake-ocr"
        assert ocr_extraction["ocr_version"] == "9.9"
        assert ocr_extraction["warnings"][0]["kind"] == "low_confidence"
        assert ocr_extraction["blocks"][1]["kind"] == "display_formula"
        assert len(engine.paths) == 1 and engine.paths[0].is_file()

        edited = reader.update_markdown(extraction_id, r"Edited: $x = 2$")
        assert extraction_of(edited)["markdown"] == r"Edited: $x = 2$"

        saved = reader.save_page(extraction_id)
        saved_extraction = extraction_of(saved)
        assert saved_extraction["has_image"] is True
        assert saved_extraction["image_data_url"].startswith("data:image/jpeg;base64,")
        saved_files = list((capture_store.saved_dir).iterdir())
        assert len(saved_files) == 1
        assert capture_store.temp_path(extraction["capture_id"]) is None

        reopened = reader.get_extraction(extraction_id)
        assert reopened["markdown"] == r"Edited: $x = 2$"
        assert reopened["id"] == extraction_id
        listed = reader.list_extractions()
        assert listed[0]["id"] == extraction_id
        assert listed[0]["has_image"] is True

        deleted = reader.delete_extraction(extraction_id)
        assert deleted["deleted"] == extraction_id
        assert deleted["state"]["extractions"] == []
        assert not saved_files[0].exists()
        assert store.get_extraction(extraction_id) is None
        with pytest.raises(ExtractionNotFoundError):
            reader.get_extraction(extraction_id)
    finally:
        store.close()


async def test_reader_capture_region_cancel_and_fullscreen(tmp_path: Path) -> None:
    reader, store, capture_store, _ = make_reader(tmp_path, cancel_region=True)
    try:
        assert reader.capture_page() is None
        full = reader.capture_fullscreen()
        extraction = extraction_of(full)
        assert extraction["source_kind"] == "screen_full"
        assert extraction["image_data_url"].startswith("data:image/jpeg;base64,")
        assert len(reader.list_extractions()) == 1
    finally:
        store.close()

    reader2, store2, _, _ = make_reader(tmp_path / "second", cancel_region=False)
    try:
        result = reader2.capture_page()
        assert result is not None
        extraction = extraction_of(result)
        assert extraction["source_kind"] == "screen_region"
    finally:
        store2.close()


async def test_reader_ocr_failure_keeps_page_and_can_retry(tmp_path: Path) -> None:
    reader, store, _, _ = make_reader(tmp_path, engine=RuntimeError("crash"))
    try:
        imported = reader.import_data_url(make_data_url(), source_kind="clipboard")
        extraction_id = extraction_of(imported)["id"]
        with pytest.raises(OcrError, match="Local OCR failed"):
            await reader.run_ocr(extraction_id)
        record = store.get_extraction(extraction_id)
        assert record is not None
        assert record.status == "failed"
        assert reader.get_extraction(extraction_id)["image_data_url"].startswith(
            "data:image/jpeg;base64,"
        )
        with pytest.raises(InvalidInputError):
            reader.update_markdown(extraction_id, 123)  # type: ignore[arg-type]
    finally:
        store.close()


def test_reader_rejects_invalid_import_and_missing_pages(tmp_path: Path) -> None:
    reader, store, _, _ = make_reader(tmp_path)
    try:
        with pytest.raises(CaptureError):
            reader.import_data_url("not-a-data-url")
        with pytest.raises(CaptureError):
            reader.import_data_url(make_data_url(), source_kind="screen_region")
        with pytest.raises(ExtractionNotFoundError):
            reader.get_extraction(999)
        with pytest.raises(InvalidInputError):
            reader.get_extraction("1")
        with pytest.raises(InvalidInputError):
            reader.get_extraction(True)
    finally:
        store.close()


async def test_conversation_service_frames_extraction_and_preserves_followup_context(
    tmp_path: Path,
) -> None:
    reader, store, _, _ = make_reader(tmp_path)
    provider = FakeProvider(chunks_handler("Tutor reply"))
    provider.push(chunks_handler("Follow-up reply"))
    service = ConversationService(
        store=store,
        provider=provider,
        model="test/model",
        system_prompt="System prompt.",
    )
    try:
        imported = reader.import_data_url(make_data_url())
        extraction_id = extraction_of(imported)["id"]
        ocr = await reader.run_ocr(extraction_id)
        extraction = extraction_of(ocr)
        markdown = extraction["markdown"]
        assert "Quadratic formula" in markdown

        source = MessageSource(
            kind="extraction:math_tutor",
            label=extraction["source_label"],
            extraction_id=extraction_id,
        )
        chunks = [chunk async for chunk in service.stream_reply(markdown, source=source)]
        assert chunks == ["Tutor reply"]
        assert service.conversation is not None
        conversation_id = service.conversation.id

        first_request = provider.requests[0].messages
        assert first_request[0] == ChatMessage(Role.SYSTEM, "System prompt.")
        assert first_request[1].role is Role.USER
        assert "OCR mistakes" in first_request[1].content
        assert "Task mode: Math Tutor" in first_request[1].content
        assert "step by step" in first_request[1].content
        assert "Low OCR confidence" in first_request[1].content
        assert r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}" in first_request[1].content
        assert first_request[1].content.startswith("The following text was extracted locally")

        linked = store.get_extraction(extraction_id)
        assert linked is not None
        assert linked.conversation_id == conversation_id
        assert linked.status == "sent"
        assert linked.message_id is not None
        stored_messages = store.get_messages(conversation_id)
        assert stored_messages[0].source == source
        assert stored_messages[0].content == markdown

        # Follow-up question does not resend the image and keeps page context in history.
        await anext(service.stream_reply("Why is the discriminant important?"))
        followup = provider.requests[1].messages
        assert len(followup) == 4
        assert "Task mode: Math Tutor" in followup[1].content
        assert "Quadratic formula" in followup[1].content
        assert followup[2] == ChatMessage(Role.ASSISTANT, "Tutor reply")
        assert followup[3] == ChatMessage(Role.USER, "Why is the discriminant important?")
    finally:
        await service.aclose()
        store.close()


def test_reader_service_state_lists_and_warnings_serialization(tmp_path: Path) -> None:
    reader, store, _, _ = make_reader(tmp_path)
    try:
        state = reader.state()
        assert state["extractions"] == []
        assert state["ocr"]["available"] is True
        imported = reader.import_data_url(make_data_url(), source_kind="clipboard")
        extraction = extraction_of(imported)
        assert extraction["source_kind"] == "clipboard"
        store.update_extraction_result(
            extraction["id"],
            markdown=r"$x=1$",
            blocks=(),
            warnings=(
                ExtractionWarning(
                    kind="low_confidence", message="review", snippet="x=1", confidence=0.3
                ),
            ),
            ocr_engine="fake",
            ocr_version=None,
        )
        assert reader.state()["extractions"][0]["warning_count"] == 1
    finally:
        store.close()


def test_prepare_image_for_chat_persists_original_without_running_ocr(tmp_path: Path) -> None:
    reader, store, capture_store, engine = make_reader(tmp_path)
    try:
        imported = reader.import_data_url(make_data_url(), filename="screen.png")
        extraction = extraction_of(imported)
        extraction_id = extraction["id"]
        original_temp_path = capture_store.require_temp_path(extraction["capture_id"])
        original_bytes = original_temp_path.read_bytes()

        prepared = reader.prepare_image_for_chat(extraction_id)

        assert prepared.image_path is not None
        saved_path = Path(prepared.image_path)
        assert saved_path.is_file()
        assert saved_path.read_bytes() == original_bytes
        assert capture_store.temp_path(extraction["capture_id"]) is None
        assert store.get_extraction(extraction_id) == prepared
        assert engine.paths == []
    finally:
        store.close()
