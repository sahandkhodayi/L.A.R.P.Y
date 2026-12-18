"""UI-agnostic conversation management and streaming orchestration."""

from __future__ import annotations

import contextlib
from collections.abc import AsyncIterator
from dataclasses import replace

from larpy.errors import (
    ConversationNotFoundError,
    InvalidInputError,
    ProviderResponseError,
)
from larpy.models import (
    ChatMessage,
    Conversation,
    ConversationSummary,
    Role,
    StreamComplete,
    TextDelta,
)
from larpy.providers.base import ChatProvider, ProviderCapabilities
from larpy.storage.base import ConversationStore

_TITLE_MAX_LENGTH = 60
_MODEL_ID_MAX_LENGTH = 200


def _make_title(text: str) -> str:
    single_line = " ".join(text.split())
    if len(single_line) <= _TITLE_MAX_LENGTH:
        return single_line
    return single_line[: _TITLE_MAX_LENGTH - 3].rstrip() + "..."


def _normalize_model_id(model: str) -> str:
    normalized = model.strip()
    if not normalized:
        raise InvalidInputError("Model id must not be empty. Usage: /model <model-id>")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in normalized) or any(
        ch.isspace() for ch in normalized
    ):
        raise InvalidInputError("Model id must not contain whitespace or control characters.")
    if len(normalized) > _MODEL_ID_MAX_LENGTH:
        raise InvalidInputError(f"Model id must be at most {_MODEL_ID_MAX_LENGTH} characters.")
    return normalized


class ConversationService:
    """Owns the active conversation, model selection, and streaming turns.

    Persistence rules:
    - A conversation row is created lazily with the first user message.
    - The user message is saved before contacting the provider.
    - The assistant message is saved only after a complete, non-empty stream.
      Partial replies from failed or cancelled streams are never saved.
    """

    def __init__(
        self,
        *,
        store: ConversationStore,
        provider: ChatProvider,
        model: str,
        system_prompt: str = "",
    ) -> None:
        self._store = store
        self._provider = provider
        self._model = _normalize_model_id(model)
        self._system_prompt = system_prompt.strip()
        self._conversation: Conversation | None = None
        self._messages: list[ChatMessage] = []

    @property
    def conversation(self) -> Conversation | None:
        return self._conversation

    @property
    def messages(self) -> list[ChatMessage]:
        return list(self._messages)

    @property
    def model(self) -> str:
        return self._model

    @property
    def system_prompt(self) -> str:
        return self._system_prompt

    @property
    def provider_name(self) -> str:
        return self._provider.name

    @property
    def capabilities(self) -> ProviderCapabilities:
        return self._provider.capabilities

    def set_model(self, model: str) -> str:
        """Switch the model used for subsequent requests in this session."""
        self._model = _normalize_model_id(model)
        return self._model

    def resume_latest(self) -> list[ChatMessage]:
        """Load the most recently updated conversation, if one exists."""
        conversation = self._store.get_latest_conversation()
        if conversation is None:
            self.start_new()
            return []
        stored = self._store.get_messages(conversation.id)
        self._conversation = conversation
        self._messages = [message.to_chat_message() for message in stored]
        return list(self._messages)

    def start_new(self) -> None:
        """Detach from the current conversation; the next message starts a new one."""
        self._conversation = None
        self._messages = []

    def clear_current(self) -> None:
        """Delete the current conversation locally and reset the in-memory state."""
        conversation = self._conversation
        if conversation is not None:
            self._store.delete_conversation(conversation.id)
        self.start_new()

    def history(self, limit: int = 20) -> list[ConversationSummary]:
        return self._store.list_conversations(limit=limit)

    def load_conversation(self, conversation_id: int) -> list[ChatMessage]:
        """Switch to a stored conversation and return its messages."""
        conversation = self._store.get_conversation(conversation_id)
        if conversation is None:
            raise ConversationNotFoundError(f"Conversation #{conversation_id} was not found.")
        stored = self._store.get_messages(conversation.id)
        self._conversation = conversation
        self._messages = [message.to_chat_message() for message in stored]
        return list(self._messages)

    async def stream_reply(self, user_text: str) -> AsyncIterator[str]:
        """Send a user message and stream back the assistant's reply.

        Yields text deltas. The user message is persisted before the request;
        the assistant message is persisted only after successful completion.
        """
        text = user_text.strip()
        if not text:
            raise InvalidInputError("Message cannot be empty.")

        request_messages = self._build_request_messages(text)
        self._record_user_message(text)

        chunks: list[str] = []
        async for event in self._provider.stream_chat(request_messages, model=self._model):
            if isinstance(event, StreamComplete):
                break
            if isinstance(event, TextDelta) and event.text:
                chunks.append(event.text)
                yield event.text

        reply = "".join(chunks)
        if not reply.strip():
            raise ProviderResponseError("The provider returned an empty response.")
        if self._conversation is None:  # pragma: no cover - defensive invariant
            raise ProviderResponseError("The active conversation was lost while streaming.")
        stored_reply = self._store.add_message(self._conversation.id, Role.ASSISTANT, reply)
        self._conversation = replace(self._conversation, updated_at=stored_reply.created_at)
        self._messages.append(ChatMessage(role=Role.ASSISTANT, content=reply))

    async def aclose(self) -> None:
        """Release provider resources (for example, open HTTP connections)."""
        await self._provider.aclose()

    def _build_request_messages(self, user_text: str) -> list[ChatMessage]:
        messages: list[ChatMessage] = []
        if self._system_prompt:
            messages.append(ChatMessage(role=Role.SYSTEM, content=self._system_prompt))
        messages.extend(self._messages)
        messages.append(ChatMessage(role=Role.USER, content=user_text))
        return messages

    def _record_user_message(self, text: str) -> None:
        if self._conversation is None:
            conversation = self._store.create_conversation(_make_title(text))
            try:
                stored = self._store.add_message(conversation.id, Role.USER, text)
            except Exception:
                with contextlib.suppress(Exception):
                    self._store.delete_conversation(conversation.id)
                raise
            self._conversation = replace(conversation, updated_at=stored.created_at)
        else:
            stored = self._store.add_message(self._conversation.id, Role.USER, text)
            self._conversation = replace(self._conversation, updated_at=stored.created_at)
        self._messages.append(ChatMessage(role=Role.USER, content=text))
