"""Tests for the desktop Reader runtime/bridge integration."""

from __future__ import annotations

import base64
import io
import threading
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import Any

import pytest
from PIL import Image

from larpy.capture.manager import CaptureManager
from larpy.capture.store import CaptureStore
from larpy.conversation.service import ConversationService
from larpy.errors import InvalidInputError
from larpy.extraction.ocr import OcrService
from larpy.reader import ReaderService
from larpy.storage.sqlite import SQLiteConversationStore
from larpy.ui.desktop.bridge import DesktopBridge
from larpy.ui.desktop.controller import DesktopRuntime, RuntimeInfo
from larpy.ui.desktop.settings_store import DesktopSettingsStore
from tests.conftest import FakeProvider, chunks_handler


class StubAdapter:
    name = "stub"

    def capabilities(self) -> Any:
        from larpy.capture.base import CaptureCapabilities

        return CaptureCapabilities(
            platform="test", region=False, fullscreen=False, methods=(), notes=()
        )

    def capture_fullscreen(self) -> Any:
        raise AssertionError("not used")

    def capture_region(self) -> Any:
        raise AssertionError("not used")


class FakeReaderOcrEngine:
    name = "fake-ocr"
    version = "1.0"

    def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
        return [
            {"type": "text", "text": "Integral formula", "line_number": 0, "score": 0.99},
            {
                "type": "isolated",
                "text": r"\int x^2 dx = \frac{x^3}{3} + C",
                "line_number": 1,
                "score": 0.45,
            },
        ]


def png_data_url() -> str:
    buffer = io.BytesIO()
    Image.new("RGB", (32, 24), (1, 2, 3)).save(buffer, format="PNG")
    return "data:image/png;base64," + base64.b64encode(buffer.getvalue()).decode("ascii")


class ReaderRuntimeHarness:
    def __init__(
        self,
        tmp_path: Path,
        *,
        provider: FakeProvider | None = None,
        ocr: OcrService | None = None,
    ) -> None:
        self.db_path = tmp_path / "larpy.db"
        self.provider = provider or FakeProvider(chunks_handler("Reader reply"))
        self.events: list[dict[str, Any]] = []
        self.condition = threading.Condition()
        self.capture_store = CaptureStore(tmp_path / "captures")
        self.capture_manager = CaptureManager(self.capture_store, StubAdapter())
        self.ocr = ocr or OcrService(FakeReaderOcrEngine())
        self.service: ConversationService | None = None

        def service_factory() -> tuple[ConversationService, Callable[[], None]]:
            store = SQLiteConversationStore(self.db_path)
            service = ConversationService(
                store=store,
                provider=self.provider,
                model="test/model",
                system_prompt="Test system prompt.",
            )
            self.service = service
            return service, store.close

        def reader_factory(service: ConversationService) -> ReaderService:
            return ReaderService(
                store=service.store,
                capture_manager=self.capture_manager,
                ocr_service=self.ocr,
            )

        self.runtime = DesktopRuntime(
            service_factory=service_factory,
            info=RuntimeInfo(
                provider="openai_compatible",
                base_url="https://api.tokenrouter.com/v1",
                model="test/model",
                request_timeout=60.0,
                db_path=str(self.db_path),
                hotkey="Ctrl+Shift+Space",
                system_prompt_enabled=True,
            ),
            emit=self._emit,
            emit_interval=0.0,
            reader_factory=reader_factory,
        )

    def _emit(self, event: dict[str, Any]) -> None:
        with self.condition:
            self.events.append(event)
            self.condition.notify_all()

    def start(self) -> ReaderRuntimeHarness:
        self.runtime.start()
        return self

    def close(self) -> None:
        self.runtime.shutdown()

    def wait_for_type(self, event_type: str, *, timeout: float = 5.0) -> list[dict[str, Any]]:
        with self.condition:
            matched = self.condition.wait_for(
                lambda: any(event["type"] == event_type for event in self.events),
                timeout=timeout,
            )
            if not matched:
                raise AssertionError(
                    f"Timed out waiting for {event_type}: {[e['type'] for e in self.events]}"
                )
            return list(self.events)


async def test_reader_runtime_capture_ocr_save_delete_flow(tmp_path: Path) -> None:
    harness = ReaderRuntimeHarness(tmp_path).start()
    try:
        boot = harness.runtime.bootstrap()
        assert boot["reader"]["capture"]["image_import"] is True
        assert boot["reader"]["ocr"]["engine"] == "fake-ocr"
        assert boot["reader"]["ocr"]["available"] is True
        assert boot["reader"]["extractions"] == []

        imported = harness.runtime.import_image_data_url(png_data_url(), "page.png", "image_file")
        extraction = imported["extraction"]
        assert extraction["image_data_url"].startswith("data:image/jpeg;base64,")
        extraction_id = extraction["id"]
        assert imported["reader"]["extractions"][0]["id"] == extraction_id

        result = harness.runtime.run_ocr(extraction_id)
        extraction = result["extraction"]
        assert extraction["status"] == "ready"
        assert extraction["markdown"].startswith("Integral formula")
        assert r"\frac{x^3}{3} + C" in extraction["markdown"]
        assert extraction["warnings"][0]["kind"] == "low_confidence"
        assert any(event["type"] == "reader_ocr_started" for event in harness.events)

        updated = harness.runtime.update_extraction_markdown(extraction_id, r"Edited $\int x^2 dx$")
        assert updated["extraction"]["markdown"] == r"Edited $\int x^2 dx$"

        saved = harness.runtime.save_extraction(extraction_id)
        assert saved["extraction"]["has_image"] is True
        listed = harness.runtime.list_extractions()
        assert listed["extractions"][0]["id"] == extraction_id
        reopened = harness.runtime.get_extraction(extraction_id)
        assert reopened["markdown"] == r"Edited $\int x^2 dx$"

        deleted = harness.runtime.delete_extraction(extraction_id)
        assert deleted["deleted"] == extraction_id
        assert deleted["reader"]["extractions"] == []
    finally:
        harness.close()


def test_reader_runtime_sends_page_and_keeps_followup_context(tmp_path: Path) -> None:
    provider = FakeProvider(chunks_handler("Math tutor answer"))
    provider.push(chunks_handler("Follow-up answer"))
    harness = ReaderRuntimeHarness(tmp_path, provider=provider).start()
    try:
        imported = harness.runtime.import_image_data_url(png_data_url())
        extraction_id = imported["extraction"]["id"]
        harness.runtime.run_ocr(extraction_id)

        with pytest.raises(InvalidInputError, match="question"):
            harness.runtime.send_extraction(extraction_id, "ask")
        # Capturing, previewing, and running local OCR must not contact the provider.
        assert provider.requests == []

        started = harness.runtime.send_extraction(extraction_id, "math_tutor")
        assert started["turn_id"] == "turn-1"
        events = harness.wait_for_type("turn_complete")
        complete = events[-1]
        assert complete["messages"][-1]["content"] == "Math tutor answer"
        source = complete["messages"][0]["source"]
        assert source["kind"] == "extraction:math_tutor"
        assert source["extraction_id"] == extraction_id

        first_request = provider.requests[0].messages
        assert first_request[0].content == "Test system prompt."
        user_prompt = first_request[1].content
        assert "OCR mistakes" in user_prompt
        assert "Task mode: Math Tutor" in user_prompt
        assert "Low OCR confidence" in user_prompt
        assert "Integral formula" in user_prompt
        assert r"\frac{x^3}{3} + C" in user_prompt
        assert "--- BEGIN EXTRACTED PAGE ---" in user_prompt

        record = harness.runtime.get_extraction(extraction_id)
        assert record["status"] == "sent"
        assert record["conversation_id"] is not None

        harness.runtime.start_turn("Can you explain the constant C?")
        harness.wait_for_type("turn_complete")
        second_request = provider.requests[1].messages
        assert len(second_request) == 4
        assert "Task mode: Math Tutor" in second_request[1].content
        assert "Integral formula" in second_request[1].content
        assert second_request[-1].content == "Can you explain the constant C?"
        # The image is never resent as a provider message.
        assert all(isinstance(message.content, str) for message in second_request)
    finally:
        harness.close()


def test_reader_runtime_ask_mode_sends_question_with_page_context(tmp_path: Path) -> None:
    provider = FakeProvider(chunks_handler("Ask answer"))
    harness = ReaderRuntimeHarness(tmp_path, provider=provider).start()
    try:
        imported = harness.runtime.import_image_data_url(png_data_url())
        extraction_id = imported["extraction"]["id"]
        harness.runtime.run_ocr(extraction_id)
        harness.runtime.send_extraction(extraction_id, "ask", "Why is there a + C?")
        events = harness.wait_for_type("turn_complete")
        complete = events[-1]
        assert complete["messages"][-1]["content"] == "Ask answer"
        assert complete["messages"][0]["source"]["kind"] == "extraction:ask"
        user_prompt = provider.requests[0].messages[1].content
        assert "Task mode: Ask" in user_prompt
        assert "Why is there a + C?" in user_prompt
        assert "Integral formula" in user_prompt
    finally:
        harness.close()


def test_bridge_file_picker_imports_image_and_cancels_cleanly(tmp_path: Path) -> None:
    harness = ReaderRuntimeHarness(tmp_path).start()
    try:
        image_path = tmp_path / "textbook.png"
        image_path.write_bytes(base64.b64decode(png_data_url().split(",", 1)[1]))

        class FileDialogWindow:
            def __init__(self, selected: list[str] | None) -> None:
                self.selected = selected
                self.on_top = False

            def create_file_dialog(self, *args: Any, **kwargs: Any) -> list[str] | None:
                return self.selected

        bridge = DesktopBridge(harness.runtime, DesktopSettingsStore(tmp_path / "desktop.json"))
        bridge._attach_window(FileDialogWindow(None))
        assert bridge.reader_import_image_file() == {"cancelled": True, "extraction": None}

        bridge._attach_window(FileDialogWindow([str(image_path)]))
        imported = bridge.reader_import_image_file()
        assert imported["extraction"]["source_label"].startswith("Imported image · textbook.png")
        assert bridge.reader_state()["extractions"][0]["id"] == imported["extraction"]["id"]
    finally:
        harness.close()


def test_reader_runtime_ocr_failure_emits_error_event(tmp_path: Path) -> None:
    class FailingEngine:
        name = "failing"
        version = None

        def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
            raise RuntimeError("model failure")

    harness = ReaderRuntimeHarness(tmp_path, ocr=OcrService(FailingEngine())).start()
    try:
        imported = harness.runtime.import_image_data_url(png_data_url())
        extraction_id = imported["extraction"]["id"]
        with pytest.raises(Exception, match="Local OCR failed"):
            harness.runtime.run_ocr(extraction_id)
        assert any(event["type"] == "reader_ocr_error" for event in harness.events)
        assert harness.runtime.get_extraction(extraction_id)["status"] == "failed"
    finally:
        harness.close()
