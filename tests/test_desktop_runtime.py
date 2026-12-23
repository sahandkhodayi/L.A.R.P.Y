"""Tests for the thread-safe desktop backend controller."""

from __future__ import annotations

import asyncio
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest

from larpy.conversation.service import ConversationService
from larpy.errors import (
    ConversationNotFoundError,
    DesktopError,
    InvalidInputError,
    ProviderConnectionError,
    ProviderResponseError,
    StorageError,
)
from larpy.models import ChatMessage, ConnectionTestResult, Role, StreamComplete, TextDelta
from larpy.storage.sqlite import SQLiteConversationStore
from larpy.ui.desktop import controller as controller_module
from larpy.ui.desktop.controller import DesktopRuntime, RuntimeInfo
from tests.conftest import FakeProvider, chunks_handler


class RuntimeHarness:
    """Starts a DesktopRuntime against a temp SQLite DB and a FakeProvider."""

    def __init__(
        self,
        tmp_path: Path,
        *,
        provider: FakeProvider | None = None,
        emit_interval: float = 0.0,
        seed: Callable[[SQLiteConversationStore], None] | None = None,
    ) -> None:
        self.db_path = tmp_path / "larpy.db"
        self.provider = provider or FakeProvider()
        self.events: list[dict[str, Any]] = []
        self._condition = threading.Condition()
        self.service: Any = None
        self.store: Any = None
        if seed is not None:
            seed_store = SQLiteConversationStore(self.db_path)
            try:
                seed(seed_store)
            finally:
                seed_store.close()

        def factory() -> tuple[Any, Callable[[], None]]:
            store = SQLiteConversationStore(self.db_path)
            self.store = store
            service = ConversationService(
                store=store,
                provider=self.provider,
                model="test/model",
                system_prompt="Test system prompt.",
            )
            self.service = service
            return service, store.close

        self.info = RuntimeInfo(
            provider="openai_compatible",
            base_url="https://api.tokenrouter.com/v1",
            model="test/model",
            request_timeout=60.0,
            db_path=str(self.db_path),
            hotkey="Ctrl+Shift+Space",
            system_prompt_enabled=True,
        )
        self.runtime = DesktopRuntime(
            service_factory=factory,
            info=self.info,
            emit=self._emit,
            emit_interval=emit_interval,
        )

    def _emit(self, event: dict[str, Any]) -> None:
        with self._condition:
            self.events.append(event)
            self._condition.notify_all()

    def start(self) -> RuntimeHarness:
        self.runtime.start()
        return self

    def close(self) -> None:
        self.runtime.shutdown()

    def event_types(self) -> list[str]:
        with self._condition:
            return [event["type"] for event in self.events]

    def wait_for(
        self,
        predicate: Callable[[list[dict[str, Any]]], bool],
        *,
        timeout: float = 5.0,
        description: str = "expected events",
    ) -> list[dict[str, Any]]:
        with self._condition:
            matched = self._condition.wait_for(lambda: predicate(self.events), timeout=timeout)
            if not matched:
                raise AssertionError(
                    f"Timed out waiting for {description}; got {[e['type'] for e in self.events]}"
                )
            return list(self.events)

    def wait_for_type(self, event_type: str, *, timeout: float = 5.0) -> list[dict[str, Any]]:
        return self.wait_for(
            lambda events: any(event["type"] == event_type for event in events),
            timeout=timeout,
            description=event_type,
        )


def _open_store(db_path: Path) -> SQLiteConversationStore:
    return SQLiteConversationStore(db_path)


def test_runtime_connection_diagnostics_and_search(tmp_path: Path) -> None:
    class DiagnosticsProvider(FakeProvider):
        async def test_connection(self, *, model: str) -> ConnectionTestResult:
            return ConnectionTestResult(model=model, reply="L.A.R.P.Y. online", latency_ms=42)

        async def list_models(self) -> list[str]:
            return ["deepseek/deepseek-v4.1-flash-1214-free", "provider/other"]

    def seed(store: SQLiteConversationStore) -> None:
        first = store.create_conversation("Calculus notes")
        store.add_message(first.id, Role.USER, "Explain integrals and derivatives")
        second = store.create_conversation("Unrelated chat")
        store.add_message(second.id, Role.USER, "Hello there")

    provider = DiagnosticsProvider(chunks_handler("ok"))
    harness = RuntimeHarness(tmp_path, provider=provider, seed=seed).start()
    try:
        result = harness.runtime.test_connection()
        assert result == {
            "status": "ok",
            "model": "test/model",
            "reply": "L.A.R.P.Y. online",
            "latency_ms": 42,
        }
        discovered = harness.runtime.list_models()
        assert discovered["model"] == "test/model"
        assert discovered["models"][-1] == "provider/other"

        found = harness.runtime.search_conversations("integrals")
        assert [item["title"] for item in found["conversations"]] == ["Calculus notes"]
        everything = harness.runtime.search_conversations("")
        assert len(everything["conversations"]) == 2
        with pytest.raises(InvalidInputError):
            harness.runtime.search_conversations(123)
        with pytest.raises(InvalidInputError):
            harness.runtime.search_conversations("x" * 201)
    finally:
        harness.close()


def test_provider_without_diagnostics_reports_clear_error(tmp_path: Path) -> None:
    harness = RuntimeHarness(tmp_path).start()
    try:
        with pytest.raises(ProviderResponseError, match="does not support connection"):
            harness.runtime.test_connection()
        with pytest.raises(ProviderResponseError, match="does not support model discovery"):
            harness.runtime.list_models()
    finally:
        harness.close()


def test_bootstrap_restores_existing_conversation_and_metadata(tmp_path: Path) -> None:
    def seed(store: SQLiteConversationStore) -> None:
        conversation = store.create_conversation("Existing chat")
        store.add_message(conversation.id, Role.USER, "Old question")
        store.add_message(conversation.id, Role.ASSISTANT, "Old reply")

    harness = RuntimeHarness(tmp_path, seed=seed).start()
    try:
        data = harness.runtime.bootstrap()
        assert data["app"]["name"] == "L.A.R.P.Y."
        assert data["settings"]["provider"] == "openai_compatible"
        assert "api_key" not in data["settings"]
        assert data["capabilities"] == {
            "supports_streaming": True,
            "supports_vision": False,
            "supports_reasoning": False,
        }
        assert data["active_conversation"]["id"] == 1
        assert data["active_conversation"]["title"] == "Existing chat"
        assert [m["role"] for m in data["messages"]] == ["user", "assistant"]
        assert [m["content"] for m in data["messages"]] == ["Old question", "Old reply"]
        assert all(m["id"] is not None and m["created_at"] for m in data["messages"])
        assert data["conversations"][0]["message_count"] == 2
        assert data["streaming"] is False
        assert data["startup_error"] is None
    finally:
        harness.close()


def test_streaming_turn_emits_batched_deltas_and_persists(tmp_path: Path) -> None:
    provider = FakeProvider(chunks_handler("Hello", " ", "world"))
    harness = RuntimeHarness(tmp_path, provider=provider).start()
    try:
        result = harness.runtime.start_turn("Hi there")
        assert result["turn_id"] == "turn-1"
        events = harness.wait_for_type("turn_complete")
        assert events[0]["type"] == "turn_started"
        assert events[-1]["type"] == "turn_complete"
        deltas = [event for event in events if event["type"] == "text_delta"]
        assert "".join(event["text"] for event in deltas) == "Hello world"
        complete = events[-1]
        assert complete["streaming"] is False
        assert complete["active_conversation"]["title"] == "Hi there"
        assert [m["content"] for m in complete["messages"]] == ["Hi there", "Hello world"]
        assert all(m["id"] is not None for m in complete["messages"])
        assert provider.requests[0].model == "test/model"
        assert [m.content for m in provider.requests[0].messages] == [
            "Test system prompt.",
            "Hi there",
        ]

        snapshot = harness.runtime.bootstrap()
        assert [m["content"] for m in snapshot["messages"]] == ["Hi there", "Hello world"]
    finally:
        harness.close()

    reopened = _open_store(tmp_path / "larpy.db")
    try:
        messages = reopened.get_messages(1)
        assert [(m.role, m.content) for m in messages] == [
            (Role.USER, "Hi there"),
            (Role.ASSISTANT, "Hello world"),
        ]
    finally:
        reopened.close()


def test_many_fast_chunks_are_batched_for_the_ui(tmp_path: Path) -> None:
    chunks = tuple(f"tok{i} " for i in range(120))
    provider = FakeProvider(chunks_handler(*chunks))
    harness = RuntimeHarness(tmp_path, provider=provider, emit_interval=0.05).start()
    try:
        harness.runtime.start_turn("Stream a lot")
        events = harness.wait_for_type("turn_complete")
        deltas = [event for event in events if event["type"] == "text_delta"]
        assert 1 <= len(deltas) < 120
        assert "".join(event["text"] for event in deltas) == "".join(chunks)
        complete = events[-1]
        assert complete["messages"][-1]["content"] == "".join(chunks)
    finally:
        harness.close()


def test_immediate_eviction_and_multi_turn_history(tmp_path: Path) -> None:
    provider = FakeProvider(chunks_handler("First reply"))
    provider.push(chunks_handler("Second reply"))
    harness = RuntimeHarness(tmp_path, provider=provider).start()
    try:
        harness.runtime.start_turn("First question")
        harness.wait_for_type("turn_complete")
        harness.runtime.start_turn("Follow up")
        events = harness.wait_for(
            lambda evs: sum(1 for e in evs if e["type"] == "turn_complete") == 2
        )
        complete = [event for event in events if event["type"] == "turn_complete"][-1]
        assert [m["content"] for m in complete["messages"]] == [
            "First question",
            "First reply",
            "Follow up",
            "Second reply",
        ]
        assert len(provider.requests[1].messages) == 4
    finally:
        harness.close()


def test_conversation_switching_rename_delete_lifecycle(tmp_path: Path) -> None:
    provider = FakeProvider(chunks_handler("A1"))
    provider.push(chunks_handler("A2"))
    harness = RuntimeHarness(tmp_path, provider=provider).start()
    try:
        harness.runtime.start_turn("First chat")
        harness.wait_for_type("turn_complete")
        first_id = harness.runtime.bootstrap()["active_conversation"]["id"]

        fresh = harness.runtime.new_conversation()
        assert fresh["active_conversation"] is None
        assert fresh["messages"] == []
        assert [c["id"] for c in fresh["conversations"]] == [first_id]

        harness.runtime.start_turn("Second chat")
        harness.wait_for(lambda evs: sum(1 for e in evs if e["type"] == "turn_complete") == 2)
        second_state = harness.runtime.bootstrap()
        second_id = second_state["active_conversation"]["id"]
        assert second_id != first_id
        assert [c["id"] for c in second_state["conversations"]] == [second_id, first_id]

        loaded = harness.runtime.load_conversation(first_id)
        assert loaded["active_conversation"]["id"] == first_id
        assert [m["content"] for m in loaded["messages"]] == ["First chat", "A1"]

        renamed = harness.runtime.rename_conversation(first_id, "  Renamed   chat ")
        assert renamed["active_conversation"]["title"] == "Renamed chat"
        assert "messages" not in renamed
        assert [c["title"] for c in renamed["conversations"] if c["id"] == first_id] == [
            "Renamed chat"
        ]

        deleted = harness.runtime.delete_conversation(first_id)
        assert deleted["active_conversation"] is None
        assert deleted["messages"] == []
        assert [c["id"] for c in deleted["conversations"]] == [second_id]

        with pytest.raises(ConversationNotFoundError):
            harness.runtime.delete_conversation(first_id)
        with pytest.raises(ConversationNotFoundError):
            harness.runtime.load_conversation(999)
        with pytest.raises(ConversationNotFoundError):
            harness.runtime.rename_conversation(999, "Nope")
    finally:
        harness.close()


def test_cancel_turn_keeps_user_message_and_emits_cancel_event(tmp_path: Path) -> None:
    started = threading.Event()
    closed = False

    async def handler(messages: list[ChatMessage], model: str) -> Any:
        nonlocal closed
        try:
            yield TextDelta("Partial")
            started.set()
            await asyncio.Event().wait()
            yield StreamComplete()
        finally:
            closed = True

    provider = FakeProvider(handler)
    harness = RuntimeHarness(tmp_path, provider=provider).start()
    try:
        harness.runtime.start_turn("Hello")
        harness.wait_for(
            lambda events: any(e["type"] == "text_delta" for e in events),
            description="first delta",
        )
        assert started.wait(timeout=2.0)
        result = harness.runtime.cancel_turn()
        assert result["cancelled"] is True
        events = harness.wait_for_type("turn_cancelled")
        cancelled = [event for event in events if event["type"] == "turn_cancelled"][-1]
        assert cancelled["partial"] is True
        assert cancelled["streaming"] is False
        assert cancelled["active_conversation"]["title"] == "Hello"
        assert cancelled["conversations"][0]["message_count"] == 1

        deadline = time.monotonic() + 2.0
        while not closed and time.monotonic() < deadline:
            time.sleep(0.01)
        assert closed is True

        snapshot = harness.runtime.bootstrap()
        assert [m["content"] for m in snapshot["messages"]] == ["Hello"]
        assert snapshot["streaming"] is False
        assert harness.runtime.cancel_turn() == {"cancelled": False}

        provider.push(chunks_handler("Fresh reply"))
        harness.runtime.start_turn("Second try")
        events = harness.wait_for(
            lambda evs: sum(1 for e in evs if e["type"] == "turn_complete") == 1
        )
        complete = [event for event in events if event["type"] == "turn_complete"][-1]
        assert [m["content"] for m in complete["messages"]] == [
            "Hello",
            "Second try",
            "Fresh reply",
        ]
    finally:
        harness.close()


def test_provider_errors_emit_turn_error_without_persisting_partial(tmp_path: Path) -> None:
    provider = FakeProvider()
    provider.push(chunks_handler(error=ProviderConnectionError("Network down")))
    provider.push(chunks_handler("Partial ", error=ProviderConnectionError("dropped")))
    harness = RuntimeHarness(tmp_path, provider=provider).start()
    try:
        harness.runtime.start_turn("First")
        events = harness.wait_for_type("turn_error")
        error_event = events[-1]
        assert error_event["message"] == "Network down"
        assert error_event["partial"] is False
        assert error_event["streaming"] is False
        assert error_event["active_conversation"]["title"] == "First"
        assert "messages" not in error_event

        snapshot = harness.runtime.bootstrap()
        assert [m["content"] for m in snapshot["messages"]] == ["First"]

        harness.runtime.start_turn("Second")
        events = harness.wait_for(lambda evs: sum(1 for e in evs if e["type"] == "turn_error") == 2)
        second_error = [event for event in events if event["type"] == "turn_error"][-1]
        assert second_error["message"] == "dropped"
        assert second_error["partial"] is True

        snapshot = harness.runtime.bootstrap()
        assert [m["content"] for m in snapshot["messages"]] == ["First", "Second"]
    finally:
        harness.close()


def test_unexpected_provider_exception_is_reported_safely(tmp_path: Path) -> None:
    async def handler(messages: list[ChatMessage], model: str) -> Any:
        raise RuntimeError("secret detail should not be shown")
        yield  # pragma: no cover

    harness = RuntimeHarness(tmp_path, provider=FakeProvider(handler)).start()
    try:
        harness.runtime.start_turn("Hello")
        events = harness.wait_for_type("turn_error")
        message = events[-1]["message"]
        assert "RuntimeError" in message
        assert "secret detail" not in message
    finally:
        harness.close()


def test_input_validation_and_model_switching(tmp_path: Path) -> None:
    harness = RuntimeHarness(tmp_path).start()
    try:
        with pytest.raises(InvalidInputError):
            harness.runtime.start_turn("   ")
        with pytest.raises(InvalidInputError):
            harness.runtime.start_turn(123)
        with pytest.raises(InvalidInputError):
            harness.runtime.load_conversation("1")
        with pytest.raises(InvalidInputError):
            harness.runtime.load_conversation(True)
        with pytest.raises(InvalidInputError):
            harness.runtime.rename_conversation(1, 42)
        with pytest.raises(InvalidInputError):
            harness.runtime.set_model("bad model")
        with pytest.raises(InvalidInputError):
            harness.runtime.set_model(None)

        result = harness.runtime.set_model("other/model")
        assert result["model"] == "other/model"
        assert result["capabilities"]["supports_reasoning"] is False
        assert harness.runtime.bootstrap()["model"] == "other/model"
    finally:
        harness.close()


def test_start_turn_rejected_while_streaming(tmp_path: Path) -> None:
    release = threading.Event()

    async def handler(messages: list[ChatMessage], model: str) -> Any:
        yield TextDelta("Partial")
        await asyncio.to_thread(release.wait)
        yield TextDelta(" done")
        yield StreamComplete()

    harness = RuntimeHarness(tmp_path, provider=FakeProvider(handler)).start()
    try:
        harness.runtime.start_turn("First")
        harness.wait_for(
            lambda events: any(e["type"] == "text_delta" for e in events),
            description="first delta",
        )
        with pytest.raises(InvalidInputError):
            harness.runtime.start_turn("Second")
        with pytest.raises(InvalidInputError):
            harness.runtime.new_conversation()
        with pytest.raises(InvalidInputError):
            harness.runtime.delete_conversation(1)

        release.set()
        harness.wait_for_type("turn_complete")
    finally:
        release.set()
        harness.close()


def test_open_external_validates_schemes(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    opened: list[str] = []
    monkeypatch.setattr(
        controller_module.webbrowser, "open", lambda url: opened.append(url) or True
    )
    harness = RuntimeHarness(tmp_path).start()
    try:
        assert harness.runtime.open_external("https://example.com/page") == {"opened": True}
        assert opened == ["https://example.com/page"]
        for invalid in (
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://example.com",
            "https://user:pass@example.com",
            "https://example.com/a b",
            "",
            "not a url",
            123,
        ):
            with pytest.raises(InvalidInputError):
                harness.runtime.open_external(invalid)
        assert opened == ["https://example.com/page"]
    finally:
        harness.close()


def test_startup_history_error_is_exposed_without_crashing(tmp_path: Path) -> None:
    class FailingLatestStore:
        def __init__(self, inner: SQLiteConversationStore) -> None:
            self._inner = inner

        def get_latest_conversation(self) -> None:
            raise StorageError("history database unavailable")

        def __getattr__(self, name: str) -> Any:
            return getattr(self._inner, name)

    def factory() -> tuple[Any, Callable[[], None]]:
        store = SQLiteConversationStore(tmp_path / "larpy.db")
        wrapped = FailingLatestStore(store)
        service = ConversationService(
            store=wrapped,  # type: ignore[arg-type]
            provider=FakeProvider(),
            model="test/model",
        )
        return service, store.close

    runtime = DesktopRuntime(
        service_factory=factory,
        info=RuntimeInfo(
            provider="openai_compatible",
            base_url="https://api.tokenrouter.com/v1",
            model="test/model",
            request_timeout=60.0,
            db_path=str(tmp_path / "larpy.db"),
            hotkey="Ctrl+Shift+Space",
            system_prompt_enabled=False,
        ),
    )
    runtime.start()
    try:
        data = runtime.bootstrap()
        assert data["startup_error"] == "history database unavailable"
        assert data["messages"] == []
    finally:
        runtime.shutdown()


def test_shutdown_closes_provider_and_rejects_further_calls(tmp_path: Path) -> None:
    harness = RuntimeHarness(tmp_path).start()
    assert harness.provider.closed is False
    harness.close()
    assert harness.provider.closed is True
    with pytest.raises(DesktopError):
        harness.runtime.bootstrap()


def test_startup_storage_failure_propagates_from_start(tmp_path: Path) -> None:
    bad_path = tmp_path / "not-a-db-dir"
    bad_path.mkdir()

    def factory() -> tuple[Any, Callable[[], None]]:
        store = SQLiteConversationStore(bad_path)
        return None, store.close  # pragma: no cover

    runtime = DesktopRuntime(
        service_factory=factory,
        info=RuntimeInfo(
            provider="openai_compatible",
            base_url="https://api.tokenrouter.com/v1",
            model="test/model",
            request_timeout=60.0,
            db_path=str(bad_path),
            hotkey="Ctrl+Shift+Space",
            system_prompt_enabled=False,
        ),
    )
    with pytest.raises(StorageError):
        runtime.start()
