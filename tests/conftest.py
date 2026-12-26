"""Shared test fixtures: fake provider and temporary stores."""

from __future__ import annotations

from collections import deque
from collections.abc import AsyncIterator, Callable, Sequence
from dataclasses import dataclass
from pathlib import Path

import pytest

from larpy.models import ChatMessage, StreamComplete, StreamEvent, TextDelta
from larpy.providers.base import ProviderCapabilities
from larpy.storage.sqlite import SQLiteConversationStore

StreamHandler = Callable[[list[ChatMessage], str], AsyncIterator[StreamEvent]]


@dataclass(frozen=True)
class ProviderCall:
    """Recorded arguments of a fake provider request."""

    messages: list[ChatMessage]
    model: str


def chunks_handler(
    *chunks: str,
    finish_reason: str | None = "stop",
    error: BaseException | None = None,
) -> StreamHandler:
    """Build a handler that streams ``chunks`` and optionally raises ``error``."""

    async def handler(messages: list[ChatMessage], model: str) -> AsyncIterator[StreamEvent]:
        for chunk in chunks:
            yield TextDelta(chunk)
        if error is not None:
            raise error
        yield StreamComplete(finish_reason=finish_reason)

    return handler


class FakeProvider:
    """In-memory ChatProvider double for service and UI tests."""

    def __init__(
        self,
        handler: StreamHandler | None = None,
        *,
        supports_vision: bool = False,
    ) -> None:
        self._handlers: deque[StreamHandler] = deque()
        if handler is not None:
            self._handlers.append(handler)
        self._supports_vision = supports_vision
        self.requests: list[ProviderCall] = []
        self.closed = False

    @property
    def name(self) -> str:
        return "fake"

    @property
    def capabilities(self) -> ProviderCapabilities:
        return ProviderCapabilities(
            supports_streaming=True,
            supports_vision=self._supports_vision,
        )

    def push(self, handler: StreamHandler) -> None:
        self._handlers.append(handler)

    async def stream_chat(
        self, messages: Sequence[ChatMessage], *, model: str
    ) -> AsyncIterator[StreamEvent]:
        self.requests.append(ProviderCall(messages=list(messages), model=model))
        handler = self._handlers.popleft() if self._handlers else self._default_handler
        async for event in handler(list(messages), model):
            yield event

    async def aclose(self) -> None:
        self.closed = True

    @staticmethod
    async def _default_handler(
        messages: list[ChatMessage], model: str
    ) -> AsyncIterator[StreamEvent]:
        yield TextDelta("Hello")
        yield TextDelta(" from L.A.R.P.Y.")
        yield StreamComplete(finish_reason="stop")


@pytest.fixture
def fake_provider() -> FakeProvider:
    return FakeProvider()


@pytest.fixture
def store(tmp_path: Path) -> SQLiteConversationStore:
    db_path = tmp_path / "larpy-test.db"
    sqlite_store = SQLiteConversationStore(db_path)
    yield sqlite_store
    sqlite_store.close()
