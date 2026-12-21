"""Tests for the SQLite conversation store."""

from __future__ import annotations

import os
import sqlite3
import stat
from datetime import UTC, datetime
from pathlib import Path

import pytest

import larpy.storage.sqlite as sqlite_module
from larpy import storage as _storage_package  # noqa: F401 - ensures package import works
from larpy.errors import ConversationNotFoundError, StorageError
from larpy.models import Role
from larpy.storage.sqlite import SQLiteConversationStore


def test_creates_parent_directories(tmp_path: Path) -> None:
    db_path = tmp_path / "nested" / "dir" / "larpy.db"
    store = SQLiteConversationStore(db_path)
    try:
        assert db_path.is_file()
        assert store.path == db_path
    finally:
        store.close()


def test_create_and_get_conversation(store: SQLiteConversationStore) -> None:
    first = store.create_conversation("First chat")
    second = store.create_conversation("Second chat")

    assert first.id == 1
    assert second.id == 2
    assert first.title == "First chat"
    assert first.created_at.tzinfo is not None
    assert first.created_at.utcoffset() == UTC.utcoffset(first.created_at)
    assert first.updated_at == first.created_at
    assert store.get_conversation(first.id) == first
    assert store.get_conversation(second.id) == second
    assert store.get_conversation(999) is None


def test_fresh_store_has_no_conversations(store: SQLiteConversationStore) -> None:
    assert store.get_latest_conversation() is None
    assert store.list_conversations() == []
    assert store.get_messages(1) == []


def test_add_and_get_messages(store: SQLiteConversationStore) -> None:
    conversation = store.create_conversation("Chat")
    user = store.add_message(conversation.id, Role.USER, "Hello")
    assistant = store.add_message(conversation.id, Role.ASSISTANT, "Hi there")

    assert user.id < assistant.id
    assert user.conversation_id == conversation.id
    assert user.role is Role.USER
    assert user.content == "Hello"
    assert user.created_at.tzinfo is not None
    assert [
        message.to_chat_message().content for message in store.get_messages(conversation.id)
    ] == [
        "Hello",
        "Hi there",
    ]
    reloaded = store.get_conversation(conversation.id)
    assert reloaded is not None
    assert reloaded.updated_at >= conversation.updated_at


def test_add_message_to_missing_conversation_raises(
    store: SQLiteConversationStore,
) -> None:
    with pytest.raises(ConversationNotFoundError):
        store.add_message(42, Role.USER, "Hello")


def test_latest_conversation_tracks_message_updates(
    store: SQLiteConversationStore, monkeypatch: pytest.MonkeyPatch
) -> None:
    times = iter(datetime(2026, 1, 1, 10, 0, second, tzinfo=UTC) for second in range(5))
    monkeypatch.setattr(sqlite_module, "_utc_now", lambda: next(times))

    first = store.create_conversation("First")
    second = store.create_conversation("Second")
    store.add_message(first.id, Role.USER, "one")
    store.add_message(second.id, Role.USER, "two")
    latest_before = store.get_latest_conversation()
    assert latest_before is not None
    assert latest_before.id == second.id

    store.add_message(first.id, Role.ASSISTANT, "reply")
    latest = store.get_latest_conversation()
    assert latest is not None
    assert latest.id == first.id
    assert latest.updated_at == datetime(2026, 1, 1, 10, 0, 4, tzinfo=UTC)

    summaries = store.list_conversations()
    assert [summary.conversation.id for summary in summaries] == [first.id, second.id]
    assert [summary.message_count for summary in summaries] == [2, 1]
    assert store.list_conversations(limit=1) == [summaries[0]]


def test_delete_conversation_cascades_to_messages(
    store: SQLiteConversationStore, tmp_path: Path
) -> None:
    conversation = store.create_conversation("Delete me")
    store.add_message(conversation.id, Role.USER, "Hello")
    store.add_message(conversation.id, Role.ASSISTANT, "Bye")

    assert store.delete_conversation(conversation.id) is True
    assert store.delete_conversation(conversation.id) is False
    assert store.get_conversation(conversation.id) is None
    assert store.get_messages(conversation.id) == []

    db_path = store.path
    store.close()
    connection = sqlite3.connect(db_path)
    try:
        count = connection.execute("SELECT COUNT(*) FROM messages").fetchone()[0]
    finally:
        connection.close()
    assert count == 0


def test_persists_across_reopen(tmp_path: Path) -> None:
    db_path = tmp_path / "larpy.db"
    first_store = SQLiteConversationStore(db_path)
    conversation = first_store.create_conversation("Unicode ✓")
    first_store.add_message(conversation.id, Role.USER, "Héllo 🌍")
    first_store.add_message(conversation.id, Role.ASSISTANT, "x" * 10_000)
    final_conversation = first_store.get_conversation(conversation.id)
    assert final_conversation is not None
    first_store.close()

    second_store = SQLiteConversationStore(db_path)
    try:
        assert second_store.get_latest_conversation() == final_conversation
        messages = second_store.get_messages(conversation.id)
        assert [(m.role, m.content) for m in messages] == [
            (Role.USER, "Héllo 🌍"),
            (Role.ASSISTANT, "x" * 10_000),
        ]
        summaries = second_store.list_conversations()
        assert len(summaries) == 1
        assert summaries[0].message_count == 2
    finally:
        second_store.close()


def test_close_is_idempotent_and_closed_store_raises(tmp_path: Path) -> None:
    store = SQLiteConversationStore(tmp_path / "larpy.db")
    store.close()
    store.close()

    with pytest.raises(StorageError):
        store.list_conversations()
    with pytest.raises(StorageError):
        store.create_conversation("nope")
    with pytest.raises(StorageError):
        store.get_latest_conversation()


def test_directory_as_database_path_raises_storage_error(tmp_path: Path) -> None:
    with pytest.raises(StorageError) as excinfo:
        SQLiteConversationStore(tmp_path)
    assert "Could not open the conversation database" in str(excinfo.value)


def test_file_as_parent_directory_raises_storage_error(tmp_path: Path) -> None:
    parent_file = tmp_path / "not-a-directory"
    parent_file.write_text("content", encoding="utf-8")
    with pytest.raises(StorageError) as excinfo:
        SQLiteConversationStore(parent_file / "larpy.db")
    assert "Could not open the conversation database" in str(excinfo.value)


def test_out_of_range_ids_do_not_overflow(store: SQLiteConversationStore) -> None:
    huge = 2**70
    conversation = store.create_conversation("Chat")
    store.add_message(conversation.id, Role.USER, "Hello")

    assert store.get_conversation(huge) is None
    assert store.get_conversation(-huge) is None
    assert store.get_messages(huge) == []
    assert store.delete_conversation(huge) is False
    with pytest.raises(ConversationNotFoundError):
        store.add_message(huge, Role.USER, "Hello")

    # Existing data is untouched and the store remains usable.
    reloaded = store.get_conversation(conversation.id)
    assert reloaded is not None
    assert reloaded.id == conversation.id
    assert reloaded.title == "Chat"
    assert [m.content for m in store.get_messages(conversation.id)] == ["Hello"]


@pytest.mark.skipif(os.name != "posix", reason="POSIX file permissions only")
def test_database_files_use_owner_only_permissions(tmp_path: Path) -> None:
    db_path = tmp_path / "private" / "larpy.db"
    store = SQLiteConversationStore(db_path)
    try:
        conversation = store.create_conversation("Chat")
        store.add_message(conversation.id, Role.USER, "private message")
        assert stat.S_IMODE(db_path.parent.stat().st_mode) == 0o700
        assert stat.S_IMODE(db_path.stat().st_mode) == 0o600
        for suffix in ("-wal", "-shm"):
            sidecar = Path(f"{db_path}{suffix}")
            if sidecar.exists():
                assert stat.S_IMODE(sidecar.stat().st_mode) == 0o600
    finally:
        store.close()


def test_permissions_are_tightened_for_existing_database(tmp_path: Path) -> None:
    if os.name != "posix":
        pytest.skip("POSIX file permissions only")
    db_path = tmp_path / "larpy.db"
    store = SQLiteConversationStore(db_path)
    store.close()
    db_path.chmod(0o644)

    reopened = SQLiteConversationStore(db_path)
    try:
        assert stat.S_IMODE(db_path.stat().st_mode) == 0o600
    finally:
        reopened.close()


def test_corrupt_row_data_raises_storage_error(store: SQLiteConversationStore) -> None:
    conversation = store.create_conversation("Chat")
    store.add_message(conversation.id, Role.USER, "Hello")
    raw = sqlite3.connect(store.path)
    try:
        raw.execute("UPDATE messages SET created_at = 'not-a-timestamp'")
        raw.commit()
    finally:
        raw.close()

    with pytest.raises(StorageError, match="invalid timestamp"):
        store.get_messages(conversation.id)


def test_corrupt_message_role_raises_storage_error(store: SQLiteConversationStore) -> None:
    conversation = store.create_conversation("Chat")
    store.add_message(conversation.id, Role.USER, "Hello")
    raw = sqlite3.connect(store.path)
    try:
        raw.execute("PRAGMA ignore_check_constraints = ON")
        raw.execute("UPDATE messages SET role = 'hacker'")
        raw.commit()
    finally:
        raw.close()

    with pytest.raises(StorageError, match="invalid message role"):
        store.get_messages(conversation.id)


def test_corrupt_conversation_timestamp_raises_storage_error(
    store: SQLiteConversationStore,
) -> None:
    conversation = store.create_conversation("Chat")
    raw = sqlite3.connect(store.path)
    try:
        raw.execute(
            "UPDATE conversations SET updated_at = 'not-a-timestamp' WHERE id = ?",
            (conversation.id,),
        )
        raw.commit()
    finally:
        raw.close()

    with pytest.raises(StorageError, match="invalid timestamp"):
        store.get_latest_conversation()
    with pytest.raises(StorageError, match="invalid timestamp"):
        store.get_conversation(conversation.id)
    with pytest.raises(StorageError, match="invalid timestamp"):
        store.list_conversations()


def test_not_a_database_file_raises_storage_error(tmp_path: Path) -> None:
    garbage = tmp_path / "garbage.db"
    garbage.write_bytes(b"this is definitely not a sqlite database" * 20)

    with pytest.raises(StorageError) as excinfo:
        SQLiteConversationStore(garbage)
    assert "Could not open the conversation database" in str(excinfo.value)


def test_newer_schema_version_is_rejected(tmp_path: Path) -> None:
    db_path = tmp_path / "future.db"
    connection = sqlite3.connect(db_path)
    try:
        connection.execute("PRAGMA user_version = 999")
        connection.commit()
    finally:
        connection.close()

    with pytest.raises(StorageError) as excinfo:
        SQLiteConversationStore(db_path)
    assert "schema version" in str(excinfo.value)


def test_schema_version_is_current_and_has_recency_index(store: SQLiteConversationStore) -> None:
    connection = sqlite3.connect(store.path)
    try:
        version = connection.execute("PRAGMA user_version").fetchone()[0]
        indexes = {
            row[1] for row in connection.execute("PRAGMA index_list('conversations')").fetchall()
        }
    finally:
        connection.close()

    assert version == 3
    assert "idx_conversations_updated" in indexes


def test_version_1_database_migrates_without_losing_data(tmp_path: Path) -> None:
    db_path = tmp_path / "v1.db"
    raw = sqlite3.connect(db_path)
    try:
        raw.executescript(
            """
            CREATE TABLE conversations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                conversation_id INTEGER NOT NULL
                    REFERENCES conversations(id) ON DELETE CASCADE,
                role TEXT NOT NULL CHECK (role IN ('system', 'user', 'assistant')),
                content TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX idx_messages_conversation ON messages (conversation_id, id);
            INSERT INTO conversations (id, title, created_at, updated_at)
                VALUES (1, 'Old chat', '2026-01-01T10:00:00.000000+00:00',
                        '2026-01-01T10:01:00.000000+00:00');
            INSERT INTO conversations (id, title, created_at, updated_at)
                VALUES (2, 'Older chat', '2026-01-01T09:00:00.000000+00:00',
                        '2026-01-01T09:01:00.000000+00:00');
            INSERT INTO messages (conversation_id, role, content, created_at)
                VALUES (1, 'user', 'Hello old data', '2026-01-01T10:00:00.000000+00:00');
            INSERT INTO messages (conversation_id, role, content, created_at)
                VALUES (1, 'assistant', 'Still here', '2026-01-01T10:01:00.000000+00:00');
            PRAGMA user_version = 1;
            """
        )
        raw.commit()
    finally:
        raw.close()

    migrated = SQLiteConversationStore(db_path)
    try:
        connection = sqlite3.connect(db_path)
        try:
            version = connection.execute("PRAGMA user_version").fetchone()[0]
            indexes = {
                row[1]
                for row in connection.execute("PRAGMA index_list('conversations')").fetchall()
            }
            raw_messages = connection.execute(
                "SELECT conversation_id, role, content FROM messages ORDER BY id"
            ).fetchall()
        finally:
            connection.close()

        assert version == 3
        assert "idx_conversations_updated" in indexes
        assert raw_messages == [
            (1, "user", "Hello old data"),
            (1, "assistant", "Still here"),
        ]
        summaries = migrated.list_conversations()
        assert [summary.conversation.title for summary in summaries] == ["Old chat", "Older chat"]
        assert [summary.message_count for summary in summaries] == [2, 0]
        messages = migrated.get_messages(1)
        assert [(message.role, message.content) for message in messages] == [
            (Role.USER, "Hello old data"),
            (Role.ASSISTANT, "Still here"),
        ]
        assert migrated.rename_conversation(1, "Renamed") is not None
        assert migrated.get_conversation(1).title == "Renamed"  # type: ignore[union-attr]
    finally:
        migrated.close()

    # Reopening an already-migrated database is idempotent.
    reopened = SQLiteConversationStore(db_path)
    try:
        connection = sqlite3.connect(db_path)
        try:
            assert connection.execute("PRAGMA user_version").fetchone()[0] == 3
        finally:
            connection.close()
        assert [summary.conversation.title for summary in reopened.list_conversations()] == [
            "Renamed",
            "Older chat",
        ]
    finally:
        reopened.close()


def test_rename_conversation_updates_title_and_preserves_recency(
    store: SQLiteConversationStore,
) -> None:
    conversation = store.create_conversation("Original title")
    store.add_message(conversation.id, Role.USER, "Hello")
    before = store.get_conversation(conversation.id)
    assert before is not None

    renamed = store.rename_conversation(conversation.id, "Renamed")

    assert renamed is not None
    assert renamed.id == conversation.id
    assert renamed.title == "Renamed"
    assert renamed.updated_at == before.updated_at
    assert renamed.created_at == before.created_at
    assert store.get_conversation(conversation.id) == renamed


def test_rename_missing_or_out_of_range_conversation_returns_none(
    store: SQLiteConversationStore,
) -> None:
    assert store.rename_conversation(999, "Nope") is None
    assert store.rename_conversation(2**70, "Nope") is None
