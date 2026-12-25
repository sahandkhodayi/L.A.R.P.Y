//! SQLite implementation of `LarpyStore` with WAL mode and forward migrations.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::Value;

use larpy_core::models::{
    Conversation, ConversationSummary, ExtractionBlock, ExtractionRecord, ExtractionWarning,
    MessageSource, NewExtraction, Role, StoredMessage,
};
use larpy_core::preferences::AppPreferences;
use larpy_core::store::{ExtractionResultUpdate, LarpyStore};
use larpy_core::LarpyError;

use crate::migrations::{run_migrations, SCHEMA_VERSION};

pub struct SqliteStore {
    path: PathBuf,
    conn: Mutex<Connection>,
}

impl std::fmt::Debug for SqliteStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteStore")
            .field("path", &self.path)
            .finish()
    }
}

fn to_iso(value: DateTime<Utc>) -> String {
    value
        .with_timezone(&Utc)
        .format("%Y-%m-%dT%H:%M:%S%.6f+00:00")
        .to_string()
}

fn from_iso(value: &str) -> Result<DateTime<Utc>, LarpyError> {
    DateTime::parse_from_rfc3339(value)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| {
            LarpyError::Storage("The conversation database contains an invalid timestamp.".into())
        })
}

fn storage_error(action: &str, exc: impl std::fmt::Display) -> LarpyError {
    LarpyError::Storage(format!(
        "Could not {action} in the conversation database: {exc}"
    ))
}

#[cfg(unix)]
fn restrict_permissions(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(mode);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path, _mode: u32) {}

fn restrict_database_permissions(path: &Path) {
    restrict_permissions(path, 0o600);
    for suffix in ["-wal", "-shm"] {
        restrict_permissions(
            &PathBuf::from(format!("{}{}", path.display(), suffix)),
            0o600,
        );
    }
}

impl SqliteStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, LarpyError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|exc| {
                    LarpyError::Storage(format!(
                        "Could not open the conversation database at {}: {exc}",
                        path.display()
                    ))
                })?;
                restrict_permissions(parent, 0o700);
            }
        }
        let mut conn = Connection::open(&path).map_err(|exc| {
            LarpyError::Storage(format!(
                "Could not open the conversation database at {}: {exc}",
                path.display()
            ))
        })?;
        restrict_database_permissions(&path);
        let setup = (|| -> Result<(), LarpyError> {
            conn.execute_batch(
                "PRAGMA foreign_keys = ON;
                 PRAGMA busy_timeout = 5000;
                 PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;",
            )
            .map_err(|exc| storage_error("configure", exc))?;
            run_migrations(&mut conn)
        })();
        setup?;
        restrict_database_permissions(&path);
        Ok(Self {
            path,
            conn: Mutex::new(conn),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn schema_version(&self) -> Result<i64, LarpyError> {
        let conn = self.connection()?;
        conn.query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|exc| storage_error("read the database version", exc))
    }

    fn connection(&self) -> Result<MutexGuard<'_, Connection>, LarpyError> {
        self.conn
            .lock()
            .map_err(|_| LarpyError::Storage("The database connection lock was poisoned.".into()))
    }

    /// Import legacy `desktop.json` preferences once, if no preferences exist yet.
    pub fn import_legacy_desktop_json(&self, path: &Path) -> Result<bool, LarpyError> {
        if !path.is_file() {
            return Ok(false);
        }
        let conn = self.connection()?;
        let existing: Option<String> = conn
            .query_row(
                "SELECT value FROM preferences WHERE key = 'app'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|exc| storage_error("read preferences", exc))?;
        if existing.is_some() {
            return Ok(false);
        }
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Ok(false);
        };
        let preferences = AppPreferences::from_json_str(&raw);
        let json = preferences.to_json_pretty();
        let now = to_iso(Utc::now());
        conn.execute(
            "INSERT INTO preferences (key, value, updated_at) VALUES ('app', ?, ?)",
            params![json, now],
        )
        .map_err(|exc| storage_error("import preferences", exc))?;
        Ok(true)
    }

    pub fn support_version() -> i64 {
        SCHEMA_VERSION
    }
}

fn row_to_conversation(row: &Row<'_>) -> Result<Conversation, LarpyError> {
    let created: String = row
        .get("created_at")
        .map_err(|e| storage_error("read", e))?;
    let updated: String = row
        .get("updated_at")
        .map_err(|e| storage_error("read", e))?;
    Ok(Conversation {
        id: row.get("id").map_err(|e| storage_error("read", e))?,
        title: row.get("title").map_err(|e| storage_error("read", e))?,
        created_at: from_iso(&created)?,
        updated_at: from_iso(&updated)?,
    })
}

fn row_to_message(row: &Row<'_>) -> Result<StoredMessage, LarpyError> {
    let role_raw: String = row.get("role").map_err(|e| storage_error("read", e))?;
    let role = Role::parse(&role_raw)?;
    let created_raw: String = row
        .get("created_at")
        .map_err(|e| storage_error("read", e))?;
    let source_kind: Option<String> = row
        .get("source_kind")
        .map_err(|e| storage_error("read", e))?;
    let source_label: Option<String> = row
        .get("source_label")
        .map_err(|e| storage_error("read", e))?;
    let source_id: Option<i64> = row.get("source_id").map_err(|e| storage_error("read", e))?;
    let source = if source_kind.is_some() || source_label.is_some() {
        Some(MessageSource {
            kind: source_kind.unwrap_or_default(),
            label: source_label.unwrap_or_default(),
            extraction_id: source_id,
        })
    } else {
        None
    };
    Ok(StoredMessage {
        id: row.get("id").map_err(|e| storage_error("read", e))?,
        conversation_id: row
            .get("conversation_id")
            .map_err(|e| storage_error("read", e))?,
        role,
        content: row.get("content").map_err(|e| storage_error("read", e))?,
        created_at: from_iso(&created_raw)?,
        source,
    })
}

fn query_one<T, P, F>(
    conn: &Connection,
    action: &str,
    sql: &str,
    params: P,
    map: F,
) -> Result<Option<T>, LarpyError>
where
    P: rusqlite::Params,
    F: FnOnce(&Row<'_>) -> Result<T, LarpyError>,
{
    let mut statement = conn
        .prepare(sql)
        .map_err(|exc| storage_error(action, exc))?;
    let mut rows = statement
        .query(params)
        .map_err(|exc| storage_error(action, exc))?;
    match rows.next().map_err(|exc| storage_error(action, exc))? {
        Some(row) => Ok(Some(map(row)?)),
        None => Ok(None),
    }
}

fn query_many<T, P, F>(
    conn: &Connection,
    action: &str,
    sql: &str,
    params: P,
    mut map: F,
) -> Result<Vec<T>, LarpyError>
where
    P: rusqlite::Params,
    F: FnMut(&Row<'_>) -> Result<T, LarpyError>,
{
    let mut statement = conn
        .prepare(sql)
        .map_err(|exc| storage_error(action, exc))?;
    let mut rows = statement
        .query(params)
        .map_err(|exc| storage_error(action, exc))?;
    let mut results = Vec::new();
    while let Some(row) = rows.next().map_err(|exc| storage_error(action, exc))? {
        results.push(map(row)?);
    }
    Ok(results)
}

fn row_to_summary(row: &Row<'_>) -> Result<ConversationSummary, LarpyError> {
    Ok(ConversationSummary {
        conversation: row_to_conversation(row)?,
        message_count: row
            .get::<_, i64>("message_count")
            .map_err(|e| storage_error("read", e))? as u32,
    })
}

fn parse_json_list(value: &str, label: &str) -> Result<Vec<Value>, LarpyError> {
    let parsed: Value = serde_json::from_str(value).map_err(|_| {
        LarpyError::Storage(format!(
            "The conversation database contains invalid {label} data."
        ))
    })?;
    match parsed {
        Value::Array(items) => Ok(items),
        _ => Err(LarpyError::Storage(format!(
            "The conversation database contains invalid {label} data."
        ))),
    }
}

fn parse_block(value: &Value) -> Option<ExtractionBlock> {
    let object = value.as_object()?;
    let order = object
        .get("order")
        .and_then(Value::as_i64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0);
    let line_number = object.get("line_number").and_then(Value::as_i64);
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let text = object
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let latex = object
        .get("latex")
        .and_then(Value::as_str)
        .map(str::to_string);
    let confidence = object.get("confidence").and_then(Value::as_f64);
    let bbox = object.get("bbox").and_then(|raw| {
        let array = raw.as_array()?;
        if array.len() != 4 {
            return None;
        }
        Some([
            array[0].as_f64()?,
            array[1].as_f64()?,
            array[2].as_f64()?,
            array[3].as_f64()?,
        ])
    });
    Some(ExtractionBlock {
        order,
        line_number,
        kind,
        text,
        latex,
        confidence,
        bbox,
    })
}

fn parse_warning(value: &Value) -> Option<ExtractionWarning> {
    let object = value.as_object()?;
    let parse_opt_usize = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_i64)
            .and_then(|v| usize::try_from(v).ok())
    };
    Some(ExtractionWarning {
        kind: object
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("warning")
            .to_string(),
        message: object
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        order: parse_opt_usize("order"),
        line_number: object.get("line_number").and_then(Value::as_i64),
        confidence: object.get("confidence").and_then(Value::as_f64),
        snippet: object
            .get("snippet")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

fn row_to_extraction(row: &Row<'_>) -> Result<ExtractionRecord, LarpyError> {
    let blocks_json: String = row
        .get("blocks_json")
        .map_err(|e| storage_error("read", e))?;
    let warnings_json: String = row
        .get("warnings_json")
        .map_err(|e| storage_error("read", e))?;
    let blocks = parse_json_list(&blocks_json, "extraction block")?
        .iter()
        .filter_map(parse_block)
        .collect();
    let warnings = parse_json_list(&warnings_json, "extraction warning")?
        .iter()
        .filter_map(parse_warning)
        .collect();
    let source_kind: String = row
        .get("source_kind")
        .map_err(|e| storage_error("read", e))?;
    if !matches!(
        source_kind.as_str(),
        "screen_region" | "screen_full" | "image_file" | "clipboard"
    ) {
        return Err(LarpyError::Storage(
            "The conversation database contains an invalid extraction source.".into(),
        ));
    }
    let get_time = |column: &str| -> Result<DateTime<Utc>, LarpyError> {
        let raw: String = row.get(column).map_err(|e| storage_error("read", e))?;
        from_iso(&raw)
    };
    Ok(ExtractionRecord {
        id: row.get("id").map_err(|e| storage_error("read", e))?,
        capture_id: row
            .get("capture_id")
            .map_err(|e| storage_error("read", e))?,
        conversation_id: row
            .get("conversation_id")
            .map_err(|e| storage_error("read", e))?,
        message_id: row
            .get("message_id")
            .map_err(|e| storage_error("read", e))?,
        created_at: get_time("created_at")?,
        updated_at: get_time("updated_at")?,
        captured_at: get_time("captured_at")?,
        source_kind,
        source_label: row
            .get("source_label")
            .map_err(|e| storage_error("read", e))?,
        markdown: row.get("markdown").map_err(|e| storage_error("read", e))?,
        status: row.get("status").map_err(|e| storage_error("read", e))?,
        ocr_engine: row
            .get("ocr_engine")
            .map_err(|e| storage_error("read", e))?,
        ocr_version: row
            .get("ocr_version")
            .map_err(|e| storage_error("read", e))?,
        image_path: row
            .get("image_path")
            .map_err(|e| storage_error("read", e))?,
        image_sha256: row
            .get("image_sha256")
            .map_err(|e| storage_error("read", e))?,
        width: row.get("width").map_err(|e| storage_error("read", e))?,
        height: row.get("height").map_err(|e| storage_error("read", e))?,
        blocks,
        warnings,
    })
}

impl LarpyStore for SqliteStore {
    fn create_conversation(&self, title: &str) -> Result<Conversation, LarpyError> {
        let conn = self.connection()?;
        let now = Utc::now();
        let iso = to_iso(now);
        conn.execute(
            "INSERT INTO conversations (title, created_at, updated_at) VALUES (?1, ?2, ?3)",
            params![title, iso, iso],
        )
        .map_err(|exc| storage_error("create the conversation", exc))?;
        let id = conn.last_insert_rowid();
        Ok(Conversation {
            id,
            title: title.to_string(),
            created_at: now,
            updated_at: now,
        })
    }

    fn get_conversation(&self, id: i64) -> Result<Option<Conversation>, LarpyError> {
        let conn = self.connection()?;
        query_one(
            &conn,
            "read the conversation",
            "SELECT id, title, created_at, updated_at FROM conversations WHERE id = ?1",
            params![id],
            row_to_conversation,
        )
    }

    fn rename_conversation(
        &self,
        id: i64,
        title: &str,
    ) -> Result<Option<Conversation>, LarpyError> {
        let conn = self.connection()?;
        let changed = conn
            .execute(
                "UPDATE conversations SET title = ?1 WHERE id = ?2",
                params![title, id],
            )
            .map_err(|exc| storage_error("rename the conversation", exc))?;
        if changed == 0 {
            return Ok(None);
        }
        query_one(
            &conn,
            "rename the conversation",
            "SELECT id, title, created_at, updated_at FROM conversations WHERE id = ?1",
            params![id],
            row_to_conversation,
        )
    }

    fn get_latest_conversation(&self) -> Result<Option<Conversation>, LarpyError> {
        let conn = self.connection()?;
        query_one(
            &conn,
            "read the latest conversation",
            "SELECT id, title, created_at, updated_at FROM conversations ORDER BY updated_at DESC, id DESC LIMIT 1",
            [],
            row_to_conversation,
        )
    }

    fn list_conversations(&self, limit: usize) -> Result<Vec<ConversationSummary>, LarpyError> {
        let conn = self.connection()?;
        let capped = limit.max(1) as i64;
        query_many(
            &conn,
            "list conversations",
            "SELECT c.id, c.title, c.created_at, c.updated_at, COUNT(m.id) AS message_count
             FROM conversations AS c
             LEFT JOIN messages AS m ON m.conversation_id = c.id
             GROUP BY c.id
             ORDER BY c.updated_at DESC, c.id DESC
             LIMIT ?1",
            params![capped],
            row_to_summary,
        )
    }

    fn search_conversations(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ConversationSummary>, LarpyError> {
        let text = query.trim();
        if text.is_empty() {
            return self.list_conversations(limit);
        }
        let escaped = text
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        let capped = limit.clamp(1, 200) as i64;
        let conn = self.connection()?;
        query_many(
            &conn,
            "search conversations",
            "SELECT c.id, c.title, c.created_at, c.updated_at, COUNT(m.id) AS message_count
             FROM conversations AS c
             LEFT JOIN messages AS m ON m.conversation_id = c.id
             WHERE c.title LIKE ?1 ESCAPE '\\' OR EXISTS (
                 SELECT 1 FROM messages AS m2
                 WHERE m2.conversation_id = c.id AND m2.content LIKE ?1 ESCAPE '\\'
             )
             GROUP BY c.id
             ORDER BY c.updated_at DESC, c.id DESC
             LIMIT ?2",
            params![pattern, capped],
            row_to_summary,
        )
    }

    fn add_message(
        &self,
        conversation_id: i64,
        role: Role,
        content: &str,
        source: Option<&MessageSource>,
    ) -> Result<StoredMessage, LarpyError> {
        let mut conn = self.connection()?;
        let now = Utc::now();
        let iso = to_iso(now);
        let source_id = source.and_then(|s| s.extraction_id);
        let source_kind = source.map(|s| s.kind.as_str());
        let source_label = source.map(|s| s.label.as_str());
        let tx = conn
            .transaction()
            .map_err(|exc| storage_error("save the message", exc))?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM conversations WHERE id = ?1",
                params![conversation_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|exc| storage_error("save the message", exc))?;
        if exists.is_none() {
            return Err(LarpyError::ConversationNotFound(format!(
                "Conversation {conversation_id} does not exist."
            )));
        }
        tx.execute(
            "INSERT INTO messages (conversation_id, role, content, created_at, source_id, source_kind, source_label)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                conversation_id,
                role.as_str(),
                content,
                iso,
                source_id,
                source_kind,
                source_label
            ],
        )
        .map_err(|exc| storage_error("save the message", exc))?;
        let message_id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
            params![iso, conversation_id],
        )
        .map_err(|exc| storage_error("save the message", exc))?;
        tx.commit()
            .map_err(|exc| storage_error("save the message", exc))?;
        Ok(StoredMessage {
            id: message_id,
            conversation_id,
            role,
            content: content.to_string(),
            created_at: now,
            source: source.cloned(),
        })
    }

    fn get_messages(&self, conversation_id: i64) -> Result<Vec<StoredMessage>, LarpyError> {
        let conn = self.connection()?;
        query_many(
            &conn,
            "read messages",
            "SELECT id, conversation_id, role, content, created_at, source_id, source_kind, source_label
             FROM messages WHERE conversation_id = ?1 ORDER BY id ASC",
            params![conversation_id],
            row_to_message,
        )
    }

    fn delete_conversation(&self, conversation_id: i64) -> Result<bool, LarpyError> {
        let conn = self.connection()?;
        let changed = conn
            .execute(
                "DELETE FROM conversations WHERE id = ?1",
                params![conversation_id],
            )
            .map_err(|exc| storage_error("delete the conversation", exc))?;
        Ok(changed > 0)
    }

    fn create_extraction(&self, input: &NewExtraction) -> Result<ExtractionRecord, LarpyError> {
        let conn = self.connection()?;
        let now = Utc::now();
        let iso = to_iso(now);
        let captured = to_iso(input.captured_at);
        let blocks_json = serde_json::to_string(&input.blocks)
            .map_err(|exc| LarpyError::Storage(format!("Could not serialize blocks: {exc}")))?;
        let warnings_json = serde_json::to_string(&input.warnings)
            .map_err(|exc| LarpyError::Storage(format!("Could not serialize warnings: {exc}")))?;
        conn.execute(
            "INSERT INTO extractions (capture_id, created_at, updated_at, captured_at, source_kind, source_label, markdown, status, ocr_engine, ocr_version, image_sha256, width, height, blocks_json, warnings_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                input.capture_id,
                iso,
                iso,
                captured,
                input.source_kind,
                input.source_label,
                input.markdown,
                input.status,
                input.ocr_engine,
                input.ocr_version,
                input.image_sha256,
                input.width,
                input.height,
                blocks_json,
                warnings_json
            ],
        )
        .map_err(|exc| storage_error("create the extraction", exc))?;
        let id = conn.last_insert_rowid();
        Ok(ExtractionRecord {
            id,
            capture_id: input.capture_id.clone(),
            conversation_id: None,
            message_id: None,
            created_at: now,
            updated_at: now,
            captured_at: input.captured_at.with_timezone(&Utc),
            source_kind: input.source_kind.clone(),
            source_label: input.source_label.clone(),
            markdown: input.markdown.clone(),
            status: input.status.clone(),
            ocr_engine: input.ocr_engine.clone(),
            ocr_version: input.ocr_version.clone(),
            image_path: None,
            image_sha256: input.image_sha256.clone(),
            width: input.width,
            height: input.height,
            blocks: input.blocks.clone(),
            warnings: input.warnings.clone(),
        })
    }

    fn get_extraction(&self, id: i64) -> Result<Option<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        query_one(
            &conn,
            "read the extraction",
            "SELECT * FROM extractions WHERE id = ?1",
            params![id],
            row_to_extraction,
        )
    }

    fn get_extraction_by_capture_id(
        &self,
        capture_id: &str,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        query_one(
            &conn,
            "read the extraction",
            "SELECT * FROM extractions WHERE capture_id = ?1",
            params![capture_id],
            row_to_extraction,
        )
    }

    fn list_extractions(&self, limit: usize) -> Result<Vec<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        let capped = limit.clamp(1, 200) as i64;
        query_many(
            &conn,
            "list extractions",
            "SELECT * FROM extractions ORDER BY updated_at DESC, id DESC LIMIT ?1",
            params![capped],
            row_to_extraction,
        )
    }

    fn update_extraction_result(
        &self,
        id: i64,
        update: &ExtractionResultUpdate,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        let now = to_iso(Utc::now());
        let blocks_json = serde_json::to_string(&update.blocks)
            .map_err(|exc| LarpyError::Storage(format!("Could not serialize blocks: {exc}")))?;
        let warnings_json = serde_json::to_string(&update.warnings)
            .map_err(|exc| LarpyError::Storage(format!("Could not serialize warnings: {exc}")))?;
        let changed = conn
            .execute(
                "UPDATE extractions SET markdown = ?1, blocks_json = ?2, warnings_json = ?3, ocr_engine = ?4, ocr_version = ?5, status = ?6, updated_at = ?7 WHERE id = ?8",
                params![
                    update.markdown,
                    blocks_json,
                    warnings_json,
                    update.ocr_engine,
                    update.ocr_version,
                    update.status,
                    now,
                    id
                ],
            )
            .map_err(|exc| storage_error("update the extraction", exc))?;
        if changed == 0 {
            return Ok(None);
        }
        drop(conn);
        self.get_extraction(id)
    }

    fn update_extraction_markdown(
        &self,
        id: i64,
        markdown: &str,
        status: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        let now = to_iso(Utc::now());
        let changed = match status {
            None => conn.execute(
                "UPDATE extractions SET markdown = ?1, updated_at = ?2 WHERE id = ?3",
                params![markdown, now, id],
            ),
            Some(status) => conn.execute(
                "UPDATE extractions SET markdown = ?1, status = ?2, updated_at = ?3 WHERE id = ?4",
                params![markdown, status, now, id],
            ),
        }
        .map_err(|exc| storage_error("update the extraction", exc))?;
        if changed == 0 {
            return Ok(None);
        }
        drop(conn);
        self.get_extraction(id)
    }

    fn set_extraction_status(
        &self,
        id: i64,
        status: &str,
        markdown: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        let now = to_iso(Utc::now());
        let changed = match markdown {
            None => conn.execute(
                "UPDATE extractions SET status = ?1, updated_at = ?2 WHERE id = ?3",
                params![status, now, id],
            ),
            Some(markdown) => conn.execute(
                "UPDATE extractions SET status = ?1, markdown = ?2, updated_at = ?3 WHERE id = ?4",
                params![status, markdown, now, id],
            ),
        }
        .map_err(|exc| storage_error("update the extraction", exc))?;
        if changed == 0 {
            return Ok(None);
        }
        drop(conn);
        self.get_extraction(id)
    }

    fn set_extraction_image(
        &self,
        id: i64,
        image_path: Option<&str>,
        image_sha256: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        let now = to_iso(Utc::now());
        let changed = match image_path {
            None => conn.execute(
                "UPDATE extractions SET image_path = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, id],
            ),
            Some(path) => conn.execute(
                "UPDATE extractions SET image_path = ?1, image_sha256 = ?2, updated_at = ?3 WHERE id = ?4",
                params![path, image_sha256, now, id],
            ),
        }
        .map_err(|exc| storage_error("update the extraction image", exc))?;
        if changed == 0 {
            return Ok(None);
        }
        drop(conn);
        self.get_extraction(id)
    }

    fn link_extraction(
        &self,
        id: i64,
        conversation_id: i64,
        message_id: i64,
        status: &str,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let conn = self.connection()?;
        let now = to_iso(Utc::now());
        let changed = conn
            .execute(
                "UPDATE extractions SET conversation_id = ?1, message_id = ?2, status = ?3, updated_at = ?4 WHERE id = ?5",
                params![conversation_id, message_id, status, now, id],
            )
            .map_err(|exc| storage_error("link the extraction", exc))?;
        if changed == 0 {
            return Ok(None);
        }
        drop(conn);
        self.get_extraction(id)
    }

    fn delete_extraction(&self, id: i64) -> Result<Option<ExtractionRecord>, LarpyError> {
        let existing = self.get_extraction(id)?;
        let Some(existing) = existing else {
            return Ok(None);
        };
        let conn = self.connection()?;
        conn.execute("DELETE FROM extractions WHERE id = ?1", params![id])
            .map_err(|exc| storage_error("delete the extraction", exc))?;
        Ok(Some(existing))
    }

    fn clear_extractions(&self) -> Result<Vec<ExtractionRecord>, LarpyError> {
        let existing = self.list_extractions(200)?;
        let conn = self.connection()?;
        conn.execute("DELETE FROM extractions", [])
            .map_err(|exc| storage_error("clear extractions", exc))?;
        Ok(existing)
    }

    fn load_preferences(&self) -> Result<AppPreferences, LarpyError> {
        let conn = self.connection()?;
        let value: Option<String> = conn
            .query_row(
                "SELECT value FROM preferences WHERE key = 'app'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|exc| storage_error("read preferences", exc))?;
        Ok(value
            .map(|raw| AppPreferences::from_json_str(&raw))
            .unwrap_or_default())
    }

    fn save_preferences(&self, preferences: &AppPreferences) -> Result<(), LarpyError> {
        let validated = preferences.clone().validated();
        let json = validated.to_json_pretty();
        let now = to_iso(Utc::now());
        let conn = self.connection()?;
        conn.execute(
            "INSERT INTO preferences (key, value, updated_at) VALUES ('app', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![json, now],
        )
        .map_err(|exc| storage_error("save preferences", exc))?;
        Ok(())
    }
}
