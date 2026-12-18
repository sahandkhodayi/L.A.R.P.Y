"""Persistence interface for conversations."""

from __future__ import annotations

from typing import Protocol

from larpy.models import Conversation, ConversationSummary, Role, StoredMessage


class ConversationStore(Protocol):
    """Storage operations required by the conversation service."""

    def create_conversation(self, title: str) -> Conversation: ...

    def get_conversation(self, conversation_id: int) -> Conversation | None: ...

    def get_latest_conversation(self) -> Conversation | None: ...

    def list_conversations(self, limit: int = 20) -> list[ConversationSummary]: ...

    def add_message(self, conversation_id: int, role: Role, content: str) -> StoredMessage: ...

    def get_messages(self, conversation_id: int) -> list[StoredMessage]: ...

    def delete_conversation(self, conversation_id: int) -> bool: ...

    def close(self) -> None: ...
