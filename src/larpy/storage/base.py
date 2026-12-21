"""Persistence interface for conversations and reader extractions."""

from __future__ import annotations

from collections.abc import Sequence
from datetime import datetime
from typing import Protocol

from larpy.extraction.models import ExtractionBlock, ExtractionRecord, ExtractionWarning
from larpy.models import (
    Conversation,
    ConversationSummary,
    MessageSource,
    Role,
    StoredMessage,
)


class ConversationStore(Protocol):
    """Storage operations required by the conversation service and desktop runtime."""

    def create_conversation(self, title: str) -> Conversation: ...

    def get_conversation(self, conversation_id: int) -> Conversation | None: ...

    def rename_conversation(self, conversation_id: int, title: str) -> Conversation | None: ...

    def get_latest_conversation(self) -> Conversation | None: ...

    def list_conversations(self, limit: int = 20) -> list[ConversationSummary]: ...

    def search_conversations(self, query: str, limit: int = 50) -> list[ConversationSummary]: ...

    def add_message(
        self,
        conversation_id: int,
        role: Role,
        content: str,
        *,
        source: MessageSource | None = None,
    ) -> StoredMessage: ...

    def get_messages(self, conversation_id: int) -> list[StoredMessage]: ...

    def delete_conversation(self, conversation_id: int) -> bool: ...

    def create_extraction(
        self,
        *,
        capture_id: str,
        captured_at: datetime,
        source_kind: str,
        source_label: str,
        markdown: str = "",
        status: str = "captured",
        ocr_engine: str = "",
        ocr_version: str | None = None,
        image_sha256: str | None = None,
        width: int | None = None,
        height: int | None = None,
        blocks: Sequence[ExtractionBlock] = (),
        warnings: Sequence[ExtractionWarning] = (),
    ) -> ExtractionRecord: ...

    def get_extraction(self, extraction_id: int) -> ExtractionRecord | None: ...

    def get_extraction_by_capture_id(self, capture_id: str) -> ExtractionRecord | None: ...

    def list_extractions(self, limit: int = 50) -> list[ExtractionRecord]: ...

    def update_extraction_result(
        self,
        extraction_id: int,
        *,
        markdown: str,
        blocks: Sequence[ExtractionBlock],
        warnings: Sequence[ExtractionWarning],
        ocr_engine: str,
        ocr_version: str | None,
        status: str = "ready",
    ) -> ExtractionRecord | None: ...

    def update_extraction_markdown(
        self, extraction_id: int, markdown: str, *, status: str | None = None
    ) -> ExtractionRecord | None: ...

    def set_extraction_status(
        self, extraction_id: int, status: str, *, markdown: str | None = None
    ) -> ExtractionRecord | None: ...

    def set_extraction_image(
        self, extraction_id: int, *, image_path: str | None, image_sha256: str | None = None
    ) -> ExtractionRecord | None: ...

    def link_extraction(
        self,
        extraction_id: int,
        conversation_id: int,
        message_id: int,
        *,
        status: str = "sent",
    ) -> ExtractionRecord | None: ...

    def delete_extraction(self, extraction_id: int) -> ExtractionRecord | None: ...

    def clear_extractions(self) -> list[ExtractionRecord]: ...

    def close(self) -> None: ...
