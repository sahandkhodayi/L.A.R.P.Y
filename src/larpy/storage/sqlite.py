"""SQLite-backed conversation persistence.

The store is synchronous and intended for short, local, single-user queries.
Network I/O is asynchronous; local SQLite calls are small enough to run inline.
"""

from __future__ import annotations

import contextlib
import os
import sqlite3
from datetime import UTC, datetime
from pathlib import Path

from larpy.errors import ConversationNotFoundError, StorageError
from larpy.models import Conversation, ConversationSummary, Role, StoredMessage

_SCHEMA_VERSION = 2
_SCHEMA_V1 = """
CREATE TABLE IF NOT EXISTS conversations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id INTEGER NOT NULL
        REFERENCES conversations(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('system', 'user', 'assistant')),
    content TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_messages_conversation
    ON messages (conversation_id, id);
"""

# Ordered, forward-only migrations. Each migration upgrades from version N-1
# to version N and must preserve existing rows. Version 1 is the initial
# Sprint 1 schema above.
_MIGRATIONS: dict[int, tuple[str, ...]] = {
    2: (
        "CREATE INDEX IF NOT EXISTS idx_conversations_updated "
        "ON conversations (updated_at DESC, id DESC);",
    ),
}

_SQLITE_INT_MIN = -(2**63)
_SQLITE_INT_MAX = 2**63 - 1


def _fits_sqlite_int(value: int) -> bool:
    """Return whether an id can be bound as an SQLite INTEGER without overflow."""
    return _SQLITE_INT_MIN <= value <= _SQLITE_INT_MAX


def _utc_now() -> datetime:
    return datetime.now(UTC)


def _to_iso(value: datetime) -> str:
    return value.astimezone(UTC).isoformat(timespec="microseconds")


def _from_iso(value: str) -> datetime:
    try:
        parsed = datetime.fromisoformat(value)
    except (TypeError, ValueError) as exc:
        raise StorageError("The conversation database contains an invalid timestamp.") from exc
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=UTC)
    return parsed


def _restrict_database_permissions(path: Path) -> None:
    """Best-effort owner-only permissions for the database and its WAL sidecar files."""
    if os.name != "posix":
        return
    for candidate in (path, Path(f"{path}-wal"), Path(f"{path}-shm")):
        with contextlib.suppress(OSError):
            candidate.chmod(0o600)


def _storage_error(action: str, exc: sqlite3.Error) -> StorageError:
    return StorageError(f"Could not {action} in the conversation database: {exc}")


class SQLiteConversationStore:
    """Local SQLite store for conversations and their messages."""

    def __init__(self, path: Path) -> None:
        self._path = Path(path).expanduser()
        self._conn: sqlite3.Connection | None = None
        try:
            self._path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            conn = sqlite3.connect(self._path)
            self._conn = conn
            _restrict_database_permissions(self._path)
            conn.row_factory = sqlite3.Row
            conn.execute("PRAGMA foreign_keys = ON")
            conn.execute("PRAGMA busy_timeout = 5000")
            conn.execute("PRAGMA journal_mode = WAL")
            # WAL + NORMAL keeps commits fast while remaining crash-safe for local chat data.
            conn.execute("PRAGMA synchronous = NORMAL")
            _restrict_database_permissions(self._path)
            row = conn.execute("PRAGMA user_version").fetchone()
            version = int(row[0]) if row is not None else 0
            if version > _SCHEMA_VERSION:
                raise StorageError(
                    f"The conversation database at {self._path} uses schema version {version}, "
                    f"but this version of L.A.R.P.Y. supports up to {_SCHEMA_VERSION}."
                )
            if version == 0:
                conn.executescript(_SCHEMA_V1)
                version = 1
                with conn:
                    conn.execute("PRAGMA user_version = 1")
            self._migrate(conn, version)
        except StorageError:
            self.close()
            raise
        except (OSError, sqlite3.Error) as exc:
            self.close()
            raise StorageError(
                f"Could not open the conversation database at {self._path}: {exc}"
            ) from exc

    @property
    def path(self) -> Path:
        return self._path

    @staticmethod
    def _migrate(conn: sqlite3.Connection, version: int) -> None:
        """Apply forward-only migrations from ``version`` to the current schema."""
        for target in range(version + 1, _SCHEMA_VERSION + 1):
            statements = _MIGRATIONS.get(target)
            if statements is None:
                raise StorageError(
                    f"No database migration is available for schema version {target}."
                )
            try:
                with conn:
                    for statement in statements:
                        conn.execute(statement)
                    conn.execute(f"PRAGMA user_version = {target}")
            except sqlite3.Error as exc:
                raise StorageError(
                    f"Could not migrate the conversation database to schema version {target}: {exc}"
                ) from exc

    def _connection(self) -> sqlite3.Connection:
        if self._conn is None:
            raise StorageError("The conversation database is closed.")
        return self._conn

    def create_conversation(self, title: str) -> Conversation:
        conn = self._connection()
        now = _utc_now()
        try:
            with conn:
                cursor = conn.execute(
                    "INSERT INTO conversations (title, created_at, updated_at) VALUES (?, ?, ?)",
                    (title, _to_iso(now), _to_iso(now)),
                )
        except sqlite3.Error as exc:
            raise _storage_error("create the conversation", exc) from exc
        conversation_id = cursor.lastrowid
        if conversation_id is None:
            raise StorageError("Could not determine the new conversation id.")
        return Conversation(
            id=int(conversation_id),
            title=title,
            created_at=now,
            updated_at=now,
        )

    def get_conversation(self, conversation_id: int) -> Conversation | None:
        conn = self._connection()
        if not _fits_sqlite_int(conversation_id):
            return None
        try:
            row = conn.execute(
                "SELECT id, title, created_at, updated_at FROM conversations WHERE id = ?",
                (conversation_id,),
            ).fetchone()
        except sqlite3.Error as exc:
            raise _storage_error("read the conversation", exc) from exc
        return None if row is None else _row_to_conversation(row)

    def rename_conversation(self, conversation_id: int, title: str) -> Conversation | None:
        """Change a conversation's title, returning the updated record or None if missing."""
        conn = self._connection()
        if not _fits_sqlite_int(conversation_id):
            return None
        try:
            with conn:
                cursor = conn.execute(
                    "UPDATE conversations SET title = ? WHERE id = ?",
                    (title, conversation_id),
                )
                if cursor.rowcount == 0:
                    return None
                row = conn.execute(
                    "SELECT id, title, created_at, updated_at FROM conversations WHERE id = ?",
                    (conversation_id,),
                ).fetchone()
        except sqlite3.Error as exc:
            raise _storage_error("rename the conversation", exc) from exc
        return None if row is None else _row_to_conversation(row)

    def get_latest_conversation(self) -> Conversation | None:
        conn = self._connection()
        try:
            row = conn.execute(
                "SELECT id, title, created_at, updated_at FROM conversations "
                "ORDER BY updated_at DESC, id DESC LIMIT 1"
            ).fetchone()
        except sqlite3.Error as exc:
            raise _storage_error("read the latest conversation", exc) from exc
        return None if row is None else _row_to_conversation(row)

    def list_conversations(self, limit: int = 20) -> list[ConversationSummary]:
        conn = self._connection()
        capped_limit = max(1, int(limit))
        try:
            rows = conn.execute(
                "SELECT c.id, c.title, c.created_at, c.updated_at, "
                "COUNT(m.id) AS message_count "
                "FROM conversations AS c "
                "LEFT JOIN messages AS m ON m.conversation_id = c.id "
                "GROUP BY c.id "
                "ORDER BY c.updated_at DESC, c.id DESC "
                "LIMIT ?",
                (capped_limit,),
            ).fetchall()
        except sqlite3.Error as exc:
            raise _storage_error("list conversations", exc) from exc
        return [
            ConversationSummary(
                conversation=_row_to_conversation(row),
                message_count=int(row["message_count"]),
            )
            for row in rows
        ]

    def add_message(self, conversation_id: int, role: Role, content: str) -> StoredMessage:
        conn = self._connection()
        if not _fits_sqlite_int(conversation_id):
            raise ConversationNotFoundError(f"Conversation {conversation_id} does not exist.")
        now = _utc_now()
        iso = _to_iso(now)
        try:
            with conn:
                exists = conn.execute(
                    "SELECT 1 FROM conversations WHERE id = ?", (conversation_id,)
                ).fetchone()
                if exists is None:
                    raise ConversationNotFoundError(
                        f"Conversation {conversation_id} does not exist."
                    )
                cursor = conn.execute(
                    "INSERT INTO messages (conversation_id, role, content, created_at) "
                    "VALUES (?, ?, ?, ?)",
                    (conversation_id, role.value, content, iso),
                )
                conn.execute(
                    "UPDATE conversations SET updated_at = ? WHERE id = ?",
                    (iso, conversation_id),
                )
        except sqlite3.Error as exc:
            raise _storage_error("save the message", exc) from exc
        message_id = cursor.lastrowid
        if message_id is None:
            raise StorageError("Could not determine the new message id.")
        return StoredMessage(
            id=int(message_id),
            conversation_id=conversation_id,
            role=role,
            content=content,
            created_at=now,
        )

    def get_messages(self, conversation_id: int) -> list[StoredMessage]:
        conn = self._connection()
        if not _fits_sqlite_int(conversation_id):
            return []
        try:
            rows = conn.execute(
                "SELECT id, conversation_id, role, content, created_at "
                "FROM messages WHERE conversation_id = ? ORDER BY id ASC",
                (conversation_id,),
            ).fetchall()
        except sqlite3.Error as exc:
            raise _storage_error("read messages", exc) from exc
        return [_row_to_message(row) for row in rows]

    def delete_conversation(self, conversation_id: int) -> bool:
        conn = self._connection()
        if not _fits_sqlite_int(conversation_id):
            return False
        try:
            with conn:
                cursor = conn.execute("DELETE FROM conversations WHERE id = ?", (conversation_id,))
        except sqlite3.Error as exc:
            raise _storage_error("delete the conversation", exc) from exc
        return cursor.rowcount > 0

    def close(self) -> None:
        conn = self._conn
        self._conn = None
        if conn is not None:
            with contextlib.suppress(sqlite3.Error):
                conn.close()


def _row_to_conversation(row: sqlite3.Row) -> Conversation:
    return Conversation(
        id=int(row["id"]),
        title=str(row["title"]),
        created_at=_from_iso(str(row["created_at"])),
        updated_at=_from_iso(str(row["updated_at"])),
    )


def _row_to_message(row: sqlite3.Row) -> StoredMessage:
    try:
        role = Role(row["role"])
    except ValueError as exc:
        raise StorageError("The conversation database contains an invalid message role.") from exc
    return StoredMessage(
        id=int(row["id"]),
        conversation_id=int(row["conversation_id"]),
        role=role,
        content=str(row["content"]),
        created_at=_from_iso(str(row["created_at"])),
    )
