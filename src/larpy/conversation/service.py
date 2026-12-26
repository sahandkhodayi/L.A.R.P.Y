"""UI-agnostic conversation management and streaming orchestration."""

from __future__ import annotations

import base64
import contextlib
from collections.abc import AsyncIterator
from dataclasses import replace
from pathlib import Path

from larpy.capture.store import validate_image_bytes
from larpy.errors import (
    CaptureError,
    ConversationNotFoundError,
    InvalidInputError,
    ProviderResponseError,
)
from larpy.extraction.models import ExtractionWarning
from larpy.extraction.preview import mode_from_source_kind, wrap_extraction_for_provider
from larpy.models import (
    ChatMessage,
    ConnectionTestResult,
    Conversation,
    ConversationSummary,
    MessageSource,
    Role,
    StoredMessage,
    StreamComplete,
    TextDelta,
)
from larpy.providers.base import ChatProvider, ConnectionDiagnosticsProvider, ProviderCapabilities
from larpy.storage.base import ConversationStore

_TITLE_MAX_LENGTH = 60
_MANUAL_TITLE_MAX_LENGTH = 80
_MODEL_ID_MAX_LENGTH = 200


def _make_title(text: str) -> str:
    single_line = " ".join(text.split())
    if len(single_line) <= _TITLE_MAX_LENGTH:
        return single_line
    return single_line[: _TITLE_MAX_LENGTH - 3].rstrip() + "..."


def _normalize_manual_title(title: str) -> str:
    normalized = " ".join(title.split())
    if not normalized:
        raise InvalidInputError("Conversation title must not be empty.")
    if len(normalized) > _MANUAL_TITLE_MAX_LENGTH:
        raise InvalidInputError(
            f"Conversation title must be at most {_MANUAL_TITLE_MAX_LENGTH} characters."
        )
    return normalized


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
        self._records: list[StoredMessage] = []
        self._streaming = False

    @property
    def conversation(self) -> Conversation | None:
        return self._conversation

    @property
    def messages(self) -> list[ChatMessage]:
        return list(self._messages)

    @property
    def message_records(self) -> list[StoredMessage]:
        """Return active messages with persisted id and timestamp metadata."""
        return list(self._records)

    @property
    def is_streaming(self) -> bool:
        return self._streaming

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
    def store(self) -> ConversationStore:
        """Persistent store owned by this service (used by the Reader backend)."""
        return self._store

    @property
    def capabilities(self) -> ProviderCapabilities:
        return self._provider.capabilities

    def set_model(self, model: str) -> str:
        """Switch the model used for subsequent requests in this session."""
        self._model = _normalize_model_id(model)
        return self._model

    def resume_latest(self) -> list[ChatMessage]:
        """Load the most recently updated conversation, if one exists."""
        self._ensure_not_streaming("switch conversations")
        conversation = self._store.get_latest_conversation()
        if conversation is None:
            self._reset_active()
            return []
        stored = self._store.get_messages(conversation.id)
        self._activate(conversation, stored)
        return list(self._messages)

    def start_new(self) -> None:
        """Detach from the current conversation; the next message starts a new one."""
        self._ensure_not_streaming("start a new conversation")
        self._reset_active()

    def clear_current(self) -> None:
        """Delete the current conversation locally and reset the in-memory state."""
        self._ensure_not_streaming("delete the current conversation")
        conversation = self._conversation
        if conversation is not None:
            self._store.delete_conversation(conversation.id)
        self._reset_active()

    def history(self, limit: int = 20) -> list[ConversationSummary]:
        return self._store.list_conversations(limit=limit)

    def search_history(self, query: str, limit: int = 50) -> list[ConversationSummary]:
        """Search local conversations by title and message contents."""
        return self._store.search_conversations(query, limit=limit)

    def load_conversation(self, conversation_id: int) -> list[ChatMessage]:
        """Switch to a stored conversation and return its messages."""
        self._ensure_not_streaming("switch conversations")
        conversation = self._store.get_conversation(conversation_id)
        if conversation is None:
            raise ConversationNotFoundError(f"Conversation #{conversation_id} was not found.")
        stored = self._store.get_messages(conversation.id)
        self._activate(conversation, stored)
        return list(self._messages)

    def rename_conversation(self, conversation_id: int, title: str) -> Conversation:
        """Rename a stored conversation and update the active state if it matches."""
        normalized = _normalize_manual_title(title)
        updated = self._store.rename_conversation(conversation_id, normalized)
        if updated is None:
            raise ConversationNotFoundError(f"Conversation #{conversation_id} was not found.")
        if self._conversation is not None and self._conversation.id == updated.id:
            self._conversation = updated
        return updated

    def delete_conversation(self, conversation_id: int) -> None:
        """Delete a stored conversation; clear active state when it is the current one."""
        self._ensure_not_streaming("delete a conversation")
        deleted = self._store.delete_conversation(conversation_id)
        if not deleted:
            raise ConversationNotFoundError(f"Conversation #{conversation_id} was not found.")
        if self._conversation is not None and self._conversation.id == conversation_id:
            self._reset_active()

    async def stream_reply(
        self, user_text: str, *, source: MessageSource | None = None
    ) -> AsyncIterator[str]:
        """Send a user message and stream back the assistant's reply.

        Yields text deltas. The user message is persisted before the request;
        the assistant message is persisted only after successful completion.
        """
        if self._streaming:
            raise InvalidInputError("A reply is already being generated.")
        text = user_text.strip()
        if not text:
            raise InvalidInputError("Message cannot be empty.")

        retry_existing_user = bool(
            self._messages
            and len(self._records) == len(self._messages)
            and self._messages[-1].role is Role.USER
            and self._messages[-1].content == text
            and self._records[-1].source == source
        )
        request_messages = self._build_request_messages(
            text,
            source=source,
            retry_existing_user=retry_existing_user,
        )
        if (
            any(message.image_data_url is not None for message in request_messages)
            and not self._provider.capabilities.supports_vision
        ):
            raise ProviderResponseError(
                "The configured model route does not support image input. Set "
                    "LARPY_VISION_PROVIDER=openai_compatible and LARPY_VISION_MODEL to an "
                    "image-capable model in your L.A.R.P.Y. environment, then retry. "
                    "Your screenshot remains saved locally."
                )
        self._streaming = True
        try:
            if not retry_existing_user:
                self._record_user_message(text, source=source)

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
            self._records.append(stored_reply)
        finally:
            self._streaming = False

    async def test_connection(self) -> ConnectionTestResult:
        """Run the provider's real minimal completion diagnostics for the active model."""
        provider = self._provider
        if not isinstance(provider, ConnectionDiagnosticsProvider):
            raise ProviderResponseError(
                "The configured provider does not support connection diagnostics."
            )
        return await provider.test_connection(model=self._model)

    async def list_models(self) -> list[str]:
        """Discover provider models when supported by the configured adapter."""
        provider = self._provider
        if not isinstance(provider, ConnectionDiagnosticsProvider):
            raise ProviderResponseError("The configured provider does not support model discovery.")
        return await provider.list_models()

    async def aclose(self) -> None:
        """Release provider resources (for example, open HTTP connections)."""
        await self._provider.aclose()

    def _ensure_not_streaming(self, action: str) -> None:
        if self._streaming:
            raise InvalidInputError(f"Cannot {action} while a reply is being generated.")

    def _reset_active(self) -> None:
        self._conversation = None
        self._messages = []
        self._records = []

    def _activate(self, conversation: Conversation, stored: list[StoredMessage]) -> None:
        self._conversation = conversation
        self._messages = [message.to_chat_message() for message in stored]
        self._records = list(stored)

    def _extraction_warnings(self, extraction_id: int | None) -> tuple[ExtractionWarning, ...]:
        if extraction_id is None:
            return ()
        try:
            record = self._store.get_extraction(extraction_id)
        except Exception:
            return ()
        return () if record is None else record.warnings

    def _image_data_url(self, extraction_id: int | None) -> str:
        if extraction_id is None:
            raise ProviderResponseError("The screenshot attachment is missing its local reference.")
        record = self._store.get_extraction(extraction_id)
        if record is None or not record.image_path:
            raise ProviderResponseError(
                "The saved screenshot could not be found. Capture it again and retry."
            )
        path = Path(record.image_path)
        try:
            image_bytes = path.read_bytes()
        except OSError as exc:
            raise ProviderResponseError(
                "The saved screenshot could not be read. Capture it again and retry."
            ) from exc
        try:
            _width, _height, image_format = validate_image_bytes(image_bytes)
        except CaptureError as exc:
            raise ProviderResponseError(f"The saved screenshot is invalid: {exc}") from exc
        mime_type = {
            "PNG": "image/png",
            "JPEG": "image/jpeg",
            "WEBP": "image/webp",
            "BMP": "image/bmp",
        }[image_format]
        encoded = base64.b64encode(image_bytes).decode("ascii")
        return f"data:{mime_type};base64,{encoded}"

    def _build_request_messages(
        self,
        user_text: str,
        *,
        source: MessageSource | None = None,
        retry_existing_user: bool = False,
    ) -> list[ChatMessage]:
        messages: list[ChatMessage] = []
        if self._system_prompt:
            messages.append(ChatMessage(role=Role.SYSTEM, content=self._system_prompt))
        for index, message in enumerate(self._messages):
            if retry_existing_user and index == len(self._messages) - 1:
                continue
            record = self._records[index] if index < len(self._records) else None
            if (
                record is not None
                and record.source is not None
                and record.source.kind == "image"
                and message.role is Role.USER
            ):
                messages.append(
                    ChatMessage(
                        role=Role.USER,
                        content=message.content,
                        image_data_url=self._image_data_url(record.source.extraction_id),
                    )
                )
            elif (
                record is not None
                and record.source is not None
                and record.source.kind.startswith("extraction")
                and message.role is Role.USER
            ):
                messages.append(
                    ChatMessage(
                        role=Role.USER,
                        content=wrap_extraction_for_provider(
                            message.content,
                            mode=mode_from_source_kind(record.source.kind),
                            warnings=self._extraction_warnings(record.source.extraction_id),
                        ),
                    )
                )
            else:
                messages.append(message)
        if source is not None and source.kind == "image":
            final_content = user_text
            image_data_url = self._image_data_url(source.extraction_id)
        elif source is not None and source.kind.startswith("extraction"):
            final_content = wrap_extraction_for_provider(
                user_text,
                mode=mode_from_source_kind(source.kind),
                warnings=self._extraction_warnings(source.extraction_id),
            )
            image_data_url = None
        else:
            final_content = user_text
            image_data_url = None
        messages.append(
            ChatMessage(
                role=Role.USER,
                content=final_content,
                image_data_url=image_data_url,
            )
        )
        return messages

    def _record_user_message(self, text: str, *, source: MessageSource | None = None) -> None:
        if self._conversation is None:
            conversation = self._store.create_conversation(_make_title(text))
            try:
                stored = (
                    self._store.add_message(conversation.id, Role.USER, text)
                    if source is None
                    else self._store.add_message(conversation.id, Role.USER, text, source=source)
                )
            except Exception:
                with contextlib.suppress(Exception):
                    self._store.delete_conversation(conversation.id)
                raise
            self._conversation = replace(conversation, updated_at=stored.created_at)
        else:
            stored = (
                self._store.add_message(self._conversation.id, Role.USER, text)
                if source is None
                else self._store.add_message(self._conversation.id, Role.USER, text, source=source)
            )
            self._conversation = replace(self._conversation, updated_at=stored.created_at)
        self._messages.append(ChatMessage(role=Role.USER, content=text))
        self._records.append(stored)
        if (
            source is not None
            and source.extraction_id is not None
            and self._conversation is not None
        ):
            with contextlib.suppress(Exception):
                self._store.link_extraction(source.extraction_id, self._conversation.id, stored.id)
