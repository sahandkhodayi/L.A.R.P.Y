//! Forward-only schema migrations compatible with the Python L.A.R.P.Y. app.
//!
//! Schema versions:
//! - v1 (initial): conversations + messages
//! - v2: conversations updated_at index
//! - v3: Reader extractions + message source columns
//! - v4: local preferences key/value table

use rusqlite::Connection;

use larpy_core::LarpyError;

pub const SCHEMA_VERSION: i64 = 4;

pub const SCHEMA_V1: &str = r#"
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
"#;

const MIGRATION_V2: &str = r#"
CREATE INDEX IF NOT EXISTS idx_conversations_updated
    ON conversations (updated_at DESC, id DESC);
"#;

const MIGRATION_V3: &str = r#"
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

CREATE INDEX IF NOT EXISTS idx_extractions_updated
    ON extractions (updated_at DESC, id DESC);

CREATE INDEX IF NOT EXISTS idx_extractions_conversation
    ON extractions (conversation_id, id);
"#;

const MIGRATION_V4: &str = r#"
CREATE TABLE IF NOT EXISTS preferences (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
"#;

fn migration_statements(target: i64) -> Result<Vec<&'static str>, LarpyError> {
    match target {
        2 => Ok(vec![MIGRATION_V2]),
        3 => Ok(vec![
            MIGRATION_V3,
            "ALTER TABLE messages ADD COLUMN source_id INTEGER;",
            "ALTER TABLE messages ADD COLUMN source_kind TEXT;",
            "ALTER TABLE messages ADD COLUMN source_label TEXT;",
        ]),
        4 => Ok(vec![MIGRATION_V4]),
        other => Err(LarpyError::Storage(format!(
            "No database migration is available for schema version {other}."
        ))),
    }
}

/// Apply all forward migrations from the database's current `user_version`.
pub fn run_migrations(conn: &mut Connection) -> Result<(), LarpyError> {
    let current: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|exc| LarpyError::Storage(format!("Could not read database version: {exc}")))?;
    if current > SCHEMA_VERSION {
        return Err(LarpyError::Storage(format!(
            "The conversation database uses schema version {current}, but this version of L.A.R.P.Y. supports up to {SCHEMA_VERSION}."
        )));
    }
    if current == 0 {
        conn.execute_batch(SCHEMA_V1).map_err(|exc| {
            LarpyError::Storage(format!(
                "Could not initialize the conversation database: {exc}"
            ))
        })?;
        conn.pragma_update(None, "user_version", 1).map_err(|exc| {
            LarpyError::Storage(format!("Could not set database version: {exc}"))
        })?;
    }
    let start = if current == 0 { 1 } else { current };
    for target in (start + 1)..=SCHEMA_VERSION {
        let statements = migration_statements(target)?;
        let tx = conn.transaction().map_err(|exc| {
            LarpyError::Storage(format!(
                "Could not migrate the conversation database to schema version {target}: {exc}"
            ))
        })?;
        for statement in statements {
            tx.execute_batch(statement).map_err(|exc| {
                LarpyError::Storage(format!(
                    "Could not migrate the conversation database to schema version {target}: {exc}"
                ))
            })?;
        }
        tx.pragma_update(None, "user_version", target)
            .map_err(|exc| {
                LarpyError::Storage(format!(
                    "Could not migrate the conversation database to schema version {target}: {exc}"
                ))
            })?;
        tx.commit().map_err(|exc| {
            LarpyError::Storage(format!(
                "Could not migrate the conversation database to schema version {target}: {exc}"
            ))
        })?;
    }
    Ok(())
}
