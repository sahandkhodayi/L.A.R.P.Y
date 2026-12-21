"""Serializable view models passed from the backend to the desktop UI."""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from typing import Any

from larpy.models import (
    Conversation,
    ConversationSummary,
    MessageSource,
    Role,
    StoredMessage,
)


def _iso(value: datetime | None) -> str | None:
    return None if value is None else value.isoformat()


@dataclass(frozen=True, slots=True)
class MessageView:
    """A chat message with persistence metadata for rendering."""

    id: int | None
    role: Role
    content: str
    created_at: datetime | None = None
    source: MessageSource | None = None

    @classmethod
    def from_stored(cls, message: StoredMessage) -> MessageView:
        return cls(
            id=message.id,
            role=message.role,
            content=message.content,
            created_at=message.created_at,
            source=message.source,
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "role": self.role.value,
            "content": self.content,
            "created_at": _iso(self.created_at),
            "source": None if self.source is None else self.source.to_dict(),
        }


@dataclass(frozen=True, slots=True)
class ConversationView:
    """A conversation summary rendered in the sidebar."""

    id: int
    title: str
    created_at: datetime
    updated_at: datetime
    message_count: int

    @classmethod
    def from_conversation(
        cls, conversation: Conversation, message_count: int = 0
    ) -> ConversationView:
        return cls(
            id=conversation.id,
            title=conversation.title,
            created_at=conversation.created_at,
            updated_at=conversation.updated_at,
            message_count=message_count,
        )

    @classmethod
    def from_summary(cls, summary: ConversationSummary) -> ConversationView:
        return cls.from_conversation(summary.conversation, summary.message_count)

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "title": self.title,
            "created_at": _iso(self.created_at),
            "updated_at": _iso(self.updated_at),
            "message_count": self.message_count,
        }
