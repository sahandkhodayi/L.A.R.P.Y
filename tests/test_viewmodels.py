"""Tests for backend-to-desktop serializable view models."""

from __future__ import annotations

from datetime import UTC, datetime

from larpy.models import Conversation, ConversationSummary, Role, StoredMessage
from larpy.ui.viewmodels import ConversationView, MessageView


def test_message_view_from_stored_and_to_dict() -> None:
    created = datetime(2026, 12, 20, 10, 30, tzinfo=UTC)
    stored = StoredMessage(
        id=7,
        conversation_id=3,
        role=Role.ASSISTANT,
        content="hello",
        created_at=created,
    )

    view = MessageView.from_stored(stored)

    assert view == MessageView(id=7, role=Role.ASSISTANT, content="hello", created_at=created)
    assert view.to_dict() == {
        "id": 7,
        "role": "assistant",
        "content": "hello",
        "created_at": created.isoformat(),
        "source": None,
    }


def test_message_view_allows_missing_id_and_timestamp() -> None:
    view = MessageView(id=None, role=Role.USER, content="hello")

    assert view.to_dict() == {
        "id": None,
        "role": "user",
        "content": "hello",
        "created_at": None,
        "source": None,
    }


def test_message_view_includes_source_metadata() -> None:
    from larpy.models import MessageSource

    view = MessageView(
        id=1,
        role=Role.USER,
        content="extracted",
        source=MessageSource(kind="extraction", label="Captured page · 12:45", extraction_id=4),
    )
    assert view.to_dict()["source"] == {
        "kind": "extraction",
        "label": "Captured page · 12:45",
        "extraction_id": 4,
    }


def test_conversation_view_from_summary_and_to_dict() -> None:
    created = datetime(2026, 12, 20, 9, 0, tzinfo=UTC)
    updated = datetime(2026, 12, 20, 9, 5, tzinfo=UTC)
    conversation = Conversation(id=2, title="Physics", created_at=created, updated_at=updated)
    summary = ConversationSummary(conversation=conversation, message_count=4)

    view = ConversationView.from_summary(summary)

    assert view.to_dict() == {
        "id": 2,
        "title": "Physics",
        "created_at": created.isoformat(),
        "updated_at": updated.isoformat(),
        "message_count": 4,
    }


def test_conversation_view_from_conversation_defaults_message_count() -> None:
    created = datetime(2026, 12, 20, 9, 0, tzinfo=UTC)
    conversation = Conversation(id=1, title="New", created_at=created, updated_at=created)

    view = ConversationView.from_conversation(conversation)

    assert view.message_count == 0
    assert view.to_dict()["message_count"] == 0
