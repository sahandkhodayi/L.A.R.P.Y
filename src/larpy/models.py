"""Provider-neutral domain models shared across layers."""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from enum import StrEnum


class Role(StrEnum):
    """Author of a chat message."""

    SYSTEM = "system"
    USER = "user"
    ASSISTANT = "assistant"


@dataclass(frozen=True, slots=True)
class ChatMessage:
    """A single message exchanged with a chat model."""

    role: Role
    content: str
    image_data_url: str | None = None

    def to_wire(self) -> dict[str, object]:
        """Return the OpenAI-compatible wire representation.

        Text-only messages keep the compact string form. Messages with an image
        use the OpenAI-compatible multimodal content array.
        """
        if self.image_data_url is None:
            return {"role": self.role.value, "content": self.content}
        return {
            "role": self.role.value,
            "content": [
                {"type": "text", "text": self.content},
                {
                    "type": "image_url",
                    "image_url": {"url": self.image_data_url},
                },
            ],
        }


@dataclass(frozen=True, slots=True)
class Conversation:
    """A persisted conversation record."""

    id: int
    title: str
    created_at: datetime
    updated_at: datetime


@dataclass(frozen=True, slots=True)
class ConversationSummary:
    """A conversation plus aggregate metadata for history listings."""

    conversation: Conversation
    message_count: int


@dataclass(frozen=True, slots=True)
class MessageSource:
    """Non-wire source metadata associated with a user message."""

    kind: str
    label: str
    extraction_id: int | None = None

    def to_dict(self) -> dict[str, str | int | None]:
        return {
            "kind": self.kind,
            "label": self.label,
            "extraction_id": self.extraction_id,
        }


@dataclass(frozen=True, slots=True)
class StoredMessage:
    """A persisted message belonging to a conversation."""

    id: int
    conversation_id: int
    role: Role
    content: str
    created_at: datetime
    source: MessageSource | None = None

    def to_chat_message(self) -> ChatMessage:
        return ChatMessage(role=self.role, content=self.content)


@dataclass(frozen=True, slots=True)
class TextDelta:
    """Incremental text produced by a streaming completion."""

    text: str


@dataclass(frozen=True, slots=True)
class StreamComplete:
    """Terminal event of a streaming completion."""

    finish_reason: str | None = None


StreamEvent = TextDelta | StreamComplete


@dataclass(frozen=True, slots=True)
class ConnectionTestResult:
    """Result of a real, minimal provider completion used for diagnostics."""

    model: str
    reply: str
    latency_ms: int

    def to_dict(self) -> dict[str, object]:
        return {
            "status": "ok",
            "model": self.model,
            "reply": self.reply,
            "latency_ms": self.latency_ms,
        }
