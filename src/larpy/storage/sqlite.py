"""SQLite-backed conversation persistence.

The store is synchronous and intended for short, local, single-user queries.
Network I/O is asynchronous; local SQLite calls are small enough to run inline.
"""

from __future__ import annotations

import contextlib
import json
import os
import sqlite3
from collections.abc import Sequence
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from larpy.errors import ConversationNotFoundError, StorageError
from larpy.extraction.models import (
    ExtractionBlock,
    ExtractionRecord,
    ExtractionStatus,
    ExtractionWarning,
)
from larpy.models import (
    Conversation,
    ConversationSummary,
    MessageSource,
    Role,
    StoredMessage,
)

_SCHEMA_VERSION = 3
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
    3: (
        """
        CREATE TABLE IF NOT EXISTS extractions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            capture_id TEXT NOT NULL UNIQUE,
            conversation_id INTEGER REFERENCES conversations(id) ON DELETE SET NULL,
            message_id INTEGER,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            captured_at TEXT NOT NULL,
            source_kind TEXT NOT NULL,
            source_label TEXT NOT NULL,
            markdown TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'captured',
            ocr_engine TEXT NOT NULL DEFAULT '',
            ocr_version TEXT,
            image_path TEXT,
            image_sha256 TEXT,
            width INTEGER,
            height INTEGER,
            blocks_json TEXT NOT NULL DEFAULT '[]',
            warnings_json TEXT NOT NULL DEFAULT '[]'
        );
        """,
        "CREATE INDEX IF NOT EXISTS idx_extractions_updated "
        "ON extractions (updated_at DESC, id DESC);",
        "CREATE INDEX IF NOT EXISTS idx_extractions_conversation "
        "ON extractions (conversation_id, id);",
        "ALTER TABLE messages ADD COLUMN source_id INTEGER;",
        "ALTER TABLE messages ADD COLUMN source_kind TEXT;",
        "ALTER TABLE messages ADD COLUMN source_label TEXT;",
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

    def add_message(
        self,
        conversation_id: int,
        role: Role,
        content: str,
        *,
        source: MessageSource | None = None,
    ) -> StoredMessage:
        conn = self._connection()
        if not _fits_sqlite_int(conversation_id):
            raise ConversationNotFoundError(f"Conversation {conversation_id} does not exist.")
        now = _utc_now()
        iso = _to_iso(now)
        source_kind = source.kind if source is not None else None
        source_label = source.label if source is not None else None
        source_id = source.extraction_id if source is not None else None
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
                    "INSERT INTO messages "
                    "(conversation_id, role, content, created_at, source_id, source_kind, "
                    "source_label) VALUES (?, ?, ?, ?, ?, ?, ?)",
                    (
                        conversation_id,
                        role.value,
                        content,
                        iso,
                        source_id,
                        source_kind,
                        source_label,
                    ),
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
            source=source,
        )

    def get_messages(self, conversation_id: int) -> list[StoredMessage]:
        conn = self._connection()
        if not _fits_sqlite_int(conversation_id):
            return []
        try:
            rows = conn.execute(
                "SELECT id, conversation_id, role, content, created_at, source_id, "
                "source_kind, source_label FROM messages WHERE conversation_id = ? "
                "ORDER BY id ASC",
                (conversation_id,),
            ).fetchall()
        except sqlite3.Error as exc:
            raise _storage_error("read messages", exc) from exc
        return [_row_to_message(row) for row in rows]

    def search_conversations(self, query: str, limit: int = 50) -> list[ConversationSummary]:
        """Search conversation titles and message contents using local SQLite LIKE."""
        text = query.strip()
        if not text:
            return self.list_conversations(limit=limit)
        escaped = text.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_")
        pattern = f"%{escaped}%"
        capped_limit = min(200, max(1, int(limit)))
        conn = self._connection()
        try:
            rows = conn.execute(
                "SELECT c.id, c.title, c.created_at, c.updated_at, "
                "COUNT(m.id) AS message_count "
                "FROM conversations AS c "
                "LEFT JOIN messages AS m ON m.conversation_id = c.id "
                "WHERE c.title LIKE ? ESCAPE '\\' OR EXISTS ("
                "  SELECT 1 FROM messages AS m2 WHERE m2.conversation_id = c.id "
                "  AND m2.content LIKE ? ESCAPE '\\'"
                ") "
                "GROUP BY c.id "
                "ORDER BY c.updated_at DESC, c.id DESC "
                "LIMIT ?",
                (pattern, pattern, capped_limit),
            ).fetchall()
        except sqlite3.Error as exc:
            raise _storage_error("search conversations", exc) from exc
        return [
            ConversationSummary(
                conversation=_row_to_conversation(row),
                message_count=int(row["message_count"]),
            )
            for row in rows
        ]

    # ------------------------------------------------------------------
    # Reading / extraction records
    # ------------------------------------------------------------------

    def create_extraction(
        self,
        *,
        capture_id: str,
        captured_at: datetime,
        source_kind: str,
        source_label: str,
        markdown: str = "",
        status: str = ExtractionStatus.CAPTURED.value,
        ocr_engine: str = "",
        ocr_version: str | None = None,
        image_sha256: str | None = None,
        width: int | None = None,
        height: int | None = None,
        blocks: Sequence[ExtractionBlock] = (),
        warnings: Sequence[ExtractionWarning] = (),
    ) -> ExtractionRecord:
        conn = self._connection()
        now = _utc_now()
        iso = _to_iso(now)
        captured_iso = _to_iso(captured_at)
        blocks_json = json.dumps([block.to_dict() for block in blocks], ensure_ascii=False)
        warnings_json = json.dumps([warning.to_dict() for warning in warnings], ensure_ascii=False)
        try:
            with conn:
                cursor = conn.execute(
                    "INSERT INTO extractions (capture_id, created_at, updated_at, captured_at, "
                    "source_kind, source_label, markdown, status, ocr_engine, ocr_version, "
                    "image_sha256, width, height, blocks_json, warnings_json) "
                    "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    (
                        capture_id,
                        iso,
                        iso,
                        captured_iso,
                        source_kind,
                        source_label,
                        markdown,
                        status,
                        ocr_engine,
                        ocr_version,
                        image_sha256,
                        width,
                        height,
                        blocks_json,
                        warnings_json,
                    ),
                )
        except sqlite3.Error as exc:
            raise _storage_error("create the extraction", exc) from exc
        extraction_id = cursor.lastrowid
        if extraction_id is None:
            raise StorageError("Could not determine the new extraction id.")
        return ExtractionRecord(
            id=int(extraction_id),
            capture_id=capture_id,
            conversation_id=None,
            message_id=None,
            created_at=now,
            updated_at=now,
            captured_at=captured_at.astimezone(UTC),
            source_kind=source_kind,
            source_label=source_label,
            markdown=markdown,
            status=status,
            ocr_engine=ocr_engine,
            ocr_version=ocr_version,
            image_path=None,
            image_sha256=image_sha256,
            width=width,
            height=height,
            blocks=tuple(blocks),
            warnings=tuple(warnings),
        )

    def get_extraction(self, extraction_id: int) -> ExtractionRecord | None:
        conn = self._connection()
        if not _fits_sqlite_int(extraction_id):
            return None
        try:
            row = conn.execute(
                "SELECT * FROM extractions WHERE id = ?", (extraction_id,)
            ).fetchone()
        except sqlite3.Error as exc:
            raise _storage_error("read the extraction", exc) from exc
        return None if row is None else _row_to_extraction(row)

    def get_extraction_by_capture_id(self, capture_id: str) -> ExtractionRecord | None:
        conn = self._connection()
        try:
            row = conn.execute(
                "SELECT * FROM extractions WHERE capture_id = ?", (capture_id,)
            ).fetchone()
        except sqlite3.Error as exc:
            raise _storage_error("read the extraction", exc) from exc
        return None if row is None else _row_to_extraction(row)

    def list_extractions(self, limit: int = 50) -> list[ExtractionRecord]:
        conn = self._connection()
        capped_limit = min(200, max(1, int(limit)))
        try:
            rows = conn.execute(
                "SELECT * FROM extractions ORDER BY updated_at DESC, id DESC LIMIT ?",
                (capped_limit,),
            ).fetchall()
        except sqlite3.Error as exc:
            raise _storage_error("list extractions", exc) from exc
        return [_row_to_extraction(row) for row in rows]

    def update_extraction_result(
        self,
        extraction_id: int,
        *,
        markdown: str,
        blocks: Sequence[ExtractionBlock],
        warnings: Sequence[ExtractionWarning],
        ocr_engine: str,
        ocr_version: str | None,
        status: str = ExtractionStatus.READY.value,
    ) -> ExtractionRecord | None:
        conn = self._connection()
        if not _fits_sqlite_int(extraction_id):
            return None
        now = _utc_now()
        try:
            with conn:
                cursor = conn.execute(
                    "UPDATE extractions SET markdown = ?, blocks_json = ?, warnings_json = ?, "
                    "ocr_engine = ?, ocr_version = ?, status = ?, updated_at = ? WHERE id = ?",
                    (
                        markdown,
                        json.dumps([b.to_dict() for b in blocks], ensure_ascii=False),
                        json.dumps([w.to_dict() for w in warnings], ensure_ascii=False),
                        ocr_engine,
                        ocr_version,
                        status,
                        _to_iso(now),
                        extraction_id,
                    ),
                )
                if cursor.rowcount == 0:
                    return None
        except sqlite3.Error as exc:
            raise _storage_error("update the extraction", exc) from exc
        return self.get_extraction(extraction_id)

    def update_extraction_markdown(
        self,
        extraction_id: int,
        markdown: str,
        *,
        status: str | None = None,
    ) -> ExtractionRecord | None:
        conn = self._connection()
        if not _fits_sqlite_int(extraction_id):
            return None
        now = _to_iso(_utc_now())
        try:
            with conn:
                if status is None:
                    cursor = conn.execute(
                        "UPDATE extractions SET markdown = ?, updated_at = ? WHERE id = ?",
                        (markdown, now, extraction_id),
                    )
                else:
                    cursor = conn.execute(
                        "UPDATE extractions SET markdown = ?, status = ?, updated_at = ? "
                        "WHERE id = ?",
                        (markdown, status, now, extraction_id),
                    )
                if cursor.rowcount == 0:
                    return None
        except sqlite3.Error as exc:
            raise _storage_error("update the extraction", exc) from exc
        return self.get_extraction(extraction_id)

    def set_extraction_status(
        self, extraction_id: int, status: str, *, markdown: str | None = None
    ) -> ExtractionRecord | None:
        conn = self._connection()
        if not _fits_sqlite_int(extraction_id):
            return None
        now = _to_iso(_utc_now())
        try:
            with conn:
                if markdown is None:
                    cursor = conn.execute(
                        "UPDATE extractions SET status = ?, updated_at = ? WHERE id = ?",
                        (status, now, extraction_id),
                    )
                else:
                    cursor = conn.execute(
                        "UPDATE extractions SET status = ?, markdown = ?, updated_at = ? "
                        "WHERE id = ?",
                        (status, markdown, now, extraction_id),
                    )
                if cursor.rowcount == 0:
                    return None
        except sqlite3.Error as exc:
            raise _storage_error("update the extraction", exc) from exc
        return self.get_extraction(extraction_id)

    def set_extraction_image(
        self, extraction_id: int, *, image_path: str | None, image_sha256: str | None = None
    ) -> ExtractionRecord | None:
        conn = self._connection()
        if not _fits_sqlite_int(extraction_id):
            return None
        now = _to_iso(_utc_now())
        try:
            with conn:
                if image_path is None:
                    cursor = conn.execute(
                        "UPDATE extractions SET image_path = NULL, updated_at = ? WHERE id = ?",
                        (now, extraction_id),
                    )
                else:
                    cursor = conn.execute(
                        "UPDATE extractions SET image_path = ?, image_sha256 = ?, "
                        "updated_at = ? WHERE id = ?",
                        (image_path, image_sha256, now, extraction_id),
                    )
                if cursor.rowcount == 0:
                    return None
        except sqlite3.Error as exc:
            raise _storage_error("update the extraction image", exc) from exc
        return self.get_extraction(extraction_id)

    def link_extraction(
        self,
        extraction_id: int,
        conversation_id: int,
        message_id: int,
        *,
        status: str = ExtractionStatus.SENT.value,
    ) -> ExtractionRecord | None:
        conn = self._connection()
        if not (_fits_sqlite_int(extraction_id) and _fits_sqlite_int(conversation_id)):
            return None
        now = _to_iso(_utc_now())
        try:
            with conn:
                cursor = conn.execute(
                    "UPDATE extractions SET conversation_id = ?, message_id = ?, status = ?, "
                    "updated_at = ? WHERE id = ?",
                    (conversation_id, message_id, status, now, extraction_id),
                )
                if cursor.rowcount == 0:
                    return None
        except sqlite3.Error as exc:
            raise _storage_error("link the extraction", exc) from exc
        return self.get_extraction(extraction_id)

    def delete_extraction(self, extraction_id: int) -> ExtractionRecord | None:
        conn = self._connection()
        if not _fits_sqlite_int(extraction_id):
            return None
        existing = self.get_extraction(extraction_id)
        if existing is None:
            return None
        try:
            with conn:
                conn.execute("DELETE FROM extractions WHERE id = ?", (extraction_id,))
        except sqlite3.Error as exc:
            raise _storage_error("delete the extraction", exc) from exc
        return existing

    def clear_extractions(self) -> list[ExtractionRecord]:
        conn = self._connection()
        existing = self.list_extractions(limit=200)
        try:
            with conn:
                conn.execute("DELETE FROM extractions")
        except sqlite3.Error as exc:
            raise _storage_error("clear extractions", exc) from exc
        return existing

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
    source_kind = row["source_kind"]
    source_label = row["source_label"]
    source: MessageSource | None = None
    if source_kind is not None or source_label is not None:
        source_id_raw = row["source_id"]
        source = MessageSource(
            kind=str(source_kind or ""),
            label=str(source_label or ""),
            extraction_id=int(source_id_raw) if source_id_raw is not None else None,
        )
    return StoredMessage(
        id=int(row["id"]),
        conversation_id=int(row["conversation_id"]),
        role=role,
        content=str(row["content"]),
        created_at=_from_iso(str(row["created_at"])),
        source=source,
    )


def _load_json_list(value: str, *, label: str) -> list[Any]:
    try:
        parsed = json.loads(value)
    except (TypeError, json.JSONDecodeError, RecursionError) as exc:
        raise StorageError(f"The conversation database contains invalid {label} data.") from exc
    if not isinstance(parsed, list):
        raise StorageError(f"The conversation database contains invalid {label} data.")
    return parsed


def _row_to_extraction(row: sqlite3.Row) -> ExtractionRecord:
    raw_blocks = _load_json_list(str(row["blocks_json"]), label="extraction block")
    raw_warnings = _load_json_list(str(row["warnings_json"]), label="extraction warning")
    blocks = tuple(ExtractionBlock.from_dict(item) for item in raw_blocks if isinstance(item, dict))
    warnings = tuple(
        ExtractionWarning.from_dict(item) for item in raw_warnings if isinstance(item, dict)
    )
    source_kind = str(row["source_kind"])
    if source_kind not in ("screen_region", "screen_full", "image_file", "clipboard"):
        raise StorageError("The conversation database contains an invalid extraction source.")
    width_raw = row["width"]
    height_raw = row["height"]
    return ExtractionRecord(
        id=int(row["id"]),
        capture_id=str(row["capture_id"]),
        conversation_id=int(row["conversation_id"]) if row["conversation_id"] is not None else None,
        message_id=int(row["message_id"]) if row["message_id"] is not None else None,
        created_at=_from_iso(str(row["created_at"])),
        updated_at=_from_iso(str(row["updated_at"])),
        captured_at=_from_iso(str(row["captured_at"])),
        source_kind=source_kind,
        source_label=str(row["source_label"]),
        markdown=str(row["markdown"]),
        status=str(row["status"]),
        ocr_engine=str(row["ocr_engine"]),
        ocr_version=str(row["ocr_version"]) if row["ocr_version"] is not None else None,
        image_path=str(row["image_path"]) if row["image_path"] is not None else None,
        image_sha256=str(row["image_sha256"]) if row["image_sha256"] is not None else None,
        width=int(width_raw) if width_raw is not None else None,
        height=int(height_raw) if height_raw is not None else None,
        blocks=blocks,
        warnings=warnings,
    )
