"""Provider-neutral chat interface."""

from __future__ import annotations

from collections.abc import AsyncIterator, Sequence
from dataclasses import dataclass
from typing import Protocol, runtime_checkable

from larpy.models import ChatMessage, StreamEvent


@dataclass(frozen=True, slots=True)
class ProviderCapabilities:
    """Capabilities advertised by a provider/model route.

    Vision is modelled explicitly so a separate vision-capable provider can be
    added later without changing the application layer. The default
    OpenAI-compatible text route does not accept images.
    """

    supports_streaming: bool = True
    supports_vision: bool = False
    supports_reasoning: bool = False


@runtime_checkable
class ChatProvider(Protocol):
    """Minimal streaming chat interface implemented by provider adapters."""

    @property
    def name(self) -> str: ...

    @property
    def capabilities(self) -> ProviderCapabilities: ...

    def stream_chat(
        self, messages: Sequence[ChatMessage], *, model: str
    ) -> AsyncIterator[StreamEvent]:
        """Stream a completion for ``messages`` using ``model``.

        Implementations yield zero or more ``TextDelta`` events and finish with
        exactly one ``StreamComplete`` event. Failures raise a subclass of
        ``ProviderError``; cancellation propagates as ``asyncio.CancelledError``.
        """
        ...

    async def aclose(self) -> None: ...
