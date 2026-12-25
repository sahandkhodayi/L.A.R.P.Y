use std::path::{Path, PathBuf};

use chrono::Utc;
use larpy_core::models::{ExtractionBlock, ExtractionWarning, MessageSource, NewExtraction, Role};
use larpy_core::preferences::AppPreferences;
use larpy_core::store::ExtractionResultUpdate;
use larpy_core::LarpyStore;
use larpy_storage::SqliteStore;
use rusqlite::Connection;

fn temp_db(name: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "larpy-storage-{}-{}-{}",
        name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("larpy.db");
    (dir, db)
}

fn sample_new_extraction(capture_id: &str) -> NewExtraction {
    let mut input = NewExtraction::new(
        capture_id,
        Utc::now(),
        "image_file",
        "Imported image · page.png",
    );
    input.markdown = "Energy is $E = mc^2$".to_string();
    input.ocr_engine = "mock-ocr".to_string();
    input.ocr_version = Some("1.0".to_string());
    input.image_sha256 = Some("abc123".to_string());
    input.width = Some(640);
    input.height = Some(480);
    input.blocks = vec![ExtractionBlock {
        order: 0,
        line_number: Some(1),
        kind: "text".to_string(),
        text: "Energy is".to_string(),
        latex: None,
        confidence: Some(0.99),
        bbox: Some([1.0, 2.0, 3.0, 4.0]),
    }];
    input.warnings = vec![ExtractionWarning {
        kind: "low_confidence".to_string(),
        message: "Low OCR confidence (0.40) — review this formula.".to_string(),
        order: Some(1),
        line_number: None,
        confidence: Some(0.40),
        snippet: "x^2".to_string(),
    }];
    input
}

#[test]
fn new_database_has_schema_version_four_and_persists_across_reopen() {
    let (dir, db) = temp_db("reopen");
    {
        let store = SqliteStore::open(&db).unwrap();
        assert_eq!(store.schema_version().unwrap(), 4);
        let conversation = store.create_conversation("Hello world").unwrap();
        store
            .add_message(conversation.id, Role::User, "Hello", None)
            .unwrap();
        store
            .add_message(conversation.id, Role::Assistant, "Hi!", None)
            .unwrap();
        let extraction = store
            .create_extraction(&sample_new_extraction("cap1"))
            .unwrap();
        assert_eq!(extraction.id, 1);
        let prefs = AppPreferences {
            theme: "amber".into(),
            voice_consent: true,
            ..Default::default()
        };
        store.save_preferences(&prefs).unwrap();
    }
    let store = SqliteStore::open(&db).unwrap();
    let conversation = store.get_latest_conversation().unwrap().unwrap();
    assert_eq!(conversation.title, "Hello world");
    let messages = store.get_messages(conversation.id).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].content, "Hi!");
    let extraction = store.get_extraction_by_capture_id("cap1").unwrap().unwrap();
    assert_eq!(extraction.markdown, "Energy is $E = mc^2$");
    assert_eq!(extraction.blocks.len(), 1);
    assert_eq!(extraction.warnings.len(), 1);
    assert_eq!(extraction.width, Some(640));
    let prefs = store.load_preferences().unwrap();
    assert_eq!(prefs.theme, "amber");
    assert!(prefs.voice_consent);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn database_permissions_are_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, db) = temp_db("perms");
    let store = SqliteStore::open(&db).unwrap();
    drop(store);
    let mode = std::fs::metadata(&db).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let dir_mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);
    std::fs::remove_dir_all(dir).unwrap();
}

fn create_schema_v1(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE conversations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            conversation_id INTEGER NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
            role TEXT NOT NULL CHECK (role IN ('system', 'user', 'assistant')),
            content TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE INDEX idx_messages_conversation ON messages (conversation_id, id);
        PRAGMA user_version = 1;",
    )
    .unwrap();
}

#[test]
fn migrates_v1_database_without_losing_conversations() {
    let (dir, db) = temp_db("v1");
    {
        let conn = Connection::open(&db).unwrap();
        create_schema_v1(&conn);
        conn.execute(
            "INSERT INTO conversations (title, created_at, updated_at) VALUES (?1, ?2, ?2)",
            rusqlite::params!["Legacy chat", "2026-01-01T10:00:00.000000+00:00"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages (conversation_id, role, content, created_at) VALUES (1, 'user', 'Old message', '2026-01-01T10:00:01.000000+00:00')",
            [],
        )
        .unwrap();
    }
    let store = SqliteStore::open(&db).unwrap();
    assert_eq!(store.schema_version().unwrap(), 4);
    let conversation = store.get_conversation(1).unwrap().unwrap();
    assert_eq!(conversation.title, "Legacy chat");
    let messages = store.get_messages(1).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, "Old message");
    assert!(messages[0].source.is_none());
    assert!(store.list_extractions(10).unwrap().is_empty());
    assert_eq!(store.load_preferences().unwrap(), AppPreferences::default());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrates_v3_database_with_reader_and_source_data_intact() {
    let (dir, db) = temp_db("v3");
    {
        let conn = Connection::open(&db).unwrap();
        create_schema_v1(&conn);
        conn.execute_batch(
            "CREATE INDEX idx_conversations_updated ON conversations (updated_at DESC, id DESC);
             CREATE TABLE extractions (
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
             CREATE INDEX idx_extractions_updated ON extractions (updated_at DESC, id DESC);
             CREATE INDEX idx_extractions_conversation ON extractions (conversation_id, id);
             ALTER TABLE messages ADD COLUMN source_id INTEGER;
             ALTER TABLE messages ADD COLUMN source_kind TEXT;
             ALTER TABLE messages ADD COLUMN source_label TEXT;
             PRAGMA user_version = 3;",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversations (title, created_at, updated_at) VALUES ('Reader session', '2026-02-01T09:00:00.000000+00:00', '2026-02-01T09:00:05.000000+00:00')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages (conversation_id, role, content, created_at, source_id, source_kind, source_label)
             VALUES (1, 'user', 'Explain the page', '2026-02-01T09:00:02.000000+00:00', 7, 'extraction:explain', 'Imported image · page.png')",
            [],
        )
        .unwrap();
        let blocks = r#"[{"order":0,"line_number":2,"kind":"inline_formula","text":"x^2","latex":"x^2","confidence":0.42,"bbox":[1,2,3,4]},{"bad":"ignored"}]"#;
        let warnings = r#"[{"kind":"low_confidence","message":"Low OCR confidence (0.42)","order":0,"line_number":2,"confidence":0.42,"snippet":"x^2"}]"#;
        conn.execute(
            "INSERT INTO extractions (capture_id, conversation_id, message_id, created_at, updated_at, captured_at, source_kind, source_label, markdown, status, ocr_engine, ocr_version, image_path, image_sha256, width, height, blocks_json, warnings_json)
             VALUES ('capture-abc', 1, 1, '2026-02-01T09:00:00.000000+00:00', '2026-02-01T09:00:03.000000+00:00', '2026-02-01T08:59:59.000000+00:00', 'screen_region', 'Captured page · 09:00', 'Solve $x^2$', 'ready', 'pix2text', '1.1.7', '/tmp/page.png', 'deadbeef', 800, 600, ?1, ?2)",
            rusqlite::params![blocks, warnings],
        )
        .unwrap();
    }
    let store = SqliteStore::open(&db).unwrap();
    assert_eq!(store.schema_version().unwrap(), 4);
    let messages = store.get_messages(1).unwrap();
    assert_eq!(messages.len(), 1);
    let source = messages[0].source.clone().unwrap();
    assert_eq!(source.kind, "extraction:explain");
    assert_eq!(source.extraction_id, Some(7));
    let record = store
        .get_extraction_by_capture_id("capture-abc")
        .unwrap()
        .unwrap();
    assert_eq!(record.id, 1);
    assert_eq!(record.conversation_id, Some(1));
    assert_eq!(record.markdown, "Solve $x^2$");
    assert_eq!(record.source_kind, "screen_region");
    assert_eq!(record.ocr_version.as_deref(), Some("1.1.7"));
    assert_eq!(record.blocks.len(), 2);
    assert_eq!(record.blocks[0].kind, "inline_formula");
    assert_eq!(record.blocks[1].kind, "unknown");
    assert_eq!(record.blocks[0].bbox, Some([1.0, 2.0, 3.0, 4.0]));
    assert_eq!(record.warnings.len(), 1);
    assert_eq!(record.image_path.as_deref(), Some("/tmp/page.png"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn future_schema_version_is_rejected() {
    let (dir, db) = temp_db("future");
    {
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    }
    let error = SqliteStore::open(&db).unwrap_err();
    assert!(error.to_string().contains("schema version 99"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn conversation_search_and_crud_work() {
    let (dir, db) = temp_db("crud");
    let store = SqliteStore::open(&db).unwrap();
    let first = store.create_conversation("Math 100% notes").unwrap();
    store
        .add_message(first.id, Role::User, "Solve x_1 + x_2", None)
        .unwrap();
    let second = store.create_conversation("Cooking recipe").unwrap();
    store
        .add_message(second.id, Role::User, "How to bake bread", None)
        .unwrap();
    let source = MessageSource::new("extraction:quiz", "Captured page", Some(3));
    store
        .add_message(second.id, Role::User, "Quiz me", Some(&source))
        .unwrap();

    let listed = store.list_conversations(20).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].conversation.id, second.id);
    assert_eq!(listed[0].message_count, 2);

    assert_eq!(store.search_conversations("bread", 20).unwrap().len(), 1);
    assert_eq!(store.search_conversations("100%", 20).unwrap().len(), 1);
    assert_eq!(store.search_conversations("x_1", 20).unwrap().len(), 1);
    assert!(store
        .search_conversations("no-such-term", 20)
        .unwrap()
        .is_empty());
    assert_eq!(store.search_conversations("  ", 20).unwrap().len(), 2);

    let messages = store.get_messages(second.id).unwrap();
    assert_eq!(messages[1].source.as_ref().unwrap().kind, "extraction:quiz");
    assert_eq!(messages[1].source.as_ref().unwrap().extraction_id, Some(3));

    let renamed = store
        .rename_conversation(second.id, "Baking")
        .unwrap()
        .unwrap();
    assert_eq!(renamed.title, "Baking");
    assert!(store.rename_conversation(9999, "x").unwrap().is_none());
    assert!(store.add_message(9999, Role::User, "orphan", None).is_err());
    assert!(store.delete_conversation(first.id).unwrap());
    assert!(!store.delete_conversation(first.id).unwrap());
    assert!(store.get_messages(first.id).unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn extraction_lifecycle_and_metadata_roundtrip() {
    let (dir, db) = temp_db("reader");
    let store = SqliteStore::open(&db).unwrap();
    let created = store
        .create_extraction(&sample_new_extraction("cap-a"))
        .unwrap();
    let conversation = store.create_conversation("Chat").unwrap();
    let message = store
        .add_message(conversation.id, Role::User, "Explain", None)
        .unwrap();
    let update = ExtractionResultUpdate {
        markdown: "Updated $a^2 + b^2 = c^2$".into(),
        blocks: vec![ExtractionBlock {
            order: 0,
            line_number: Some(1),
            kind: "display_formula".into(),
            text: "a^2 + b^2 = c^2".into(),
            latex: Some("a^2 + b^2 = c^2".into()),
            confidence: Some(0.95),
            bbox: None,
        }],
        warnings: vec![],
        ocr_engine: "pix2text".into(),
        ocr_version: Some("1.2.0".into()),
        status: "ready".into(),
    };
    let updated = store
        .update_extraction_result(created.id, &update)
        .unwrap()
        .unwrap();
    assert_eq!(updated.markdown, "Updated $a^2 + b^2 = c^2$");
    assert_eq!(updated.blocks[0].kind, "display_formula");
    assert_eq!(updated.ocr_engine, "pix2text");
    assert!(updated.warnings.is_empty());

    let edited = store
        .update_extraction_markdown(created.id, "Manual edit", None)
        .unwrap()
        .unwrap();
    assert_eq!(edited.markdown, "Manual edit");
    let failed = store
        .set_extraction_status(created.id, "failed", None)
        .unwrap()
        .unwrap();
    assert_eq!(failed.status, "failed");
    let saved = store
        .set_extraction_image(created.id, Some("/data/captures/saved/a.png"), Some("sha"))
        .unwrap()
        .unwrap();
    assert_eq!(
        saved.image_path.as_deref(),
        Some("/data/captures/saved/a.png")
    );
    let linked = store
        .link_extraction(created.id, conversation.id, message.id, "sent")
        .unwrap()
        .unwrap();
    assert_eq!(linked.conversation_id, Some(conversation.id));
    assert_eq!(linked.message_id, Some(message.id));
    assert_eq!(linked.status, "sent");

    let listed = store.list_extractions(10).unwrap();
    assert_eq!(listed.len(), 1);
    let deleted = store.delete_extraction(created.id).unwrap().unwrap();
    assert_eq!(deleted.id, created.id);
    assert!(store.get_extraction(created.id).unwrap().is_none());
    assert!(store.delete_extraction(created.id).unwrap().is_none());
    assert!(store
        .update_extraction_result(created.id, &update)
        .unwrap()
        .is_none());
    assert!(store
        .update_extraction_markdown(created.id, "x", None)
        .unwrap()
        .is_none());
    assert!(store
        .set_extraction_status(created.id, "ready", None)
        .unwrap()
        .is_none());
    assert!(store
        .set_extraction_image(created.id, None, None)
        .unwrap()
        .is_none());
    assert!(store
        .link_extraction(created.id, 1, 1, "sent")
        .unwrap()
        .is_none());

    let second = store
        .create_extraction(&sample_new_extraction("cap-b"))
        .unwrap();
    let cleared = store.clear_extractions().unwrap();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0].id, second.id);
    assert!(store.list_extractions(10).unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn preferences_import_legacy_desktop_json_without_overwriting() {
    let (dir, db) = temp_db("prefs");
    let legacy = dir.join("desktop.json");
    std::fs::write(
        &legacy,
        r#"{"width": 1300, "height": 900, "theme": "phosphor", "voice_consent": true, "stt_language": "fa-IR", "voice_input_engine": "local", "tts_rate": 1.4}"#,
    )
    .unwrap();
    let store = SqliteStore::open(&db).unwrap();
    assert!(store.import_legacy_desktop_json(&legacy).unwrap());
    let prefs = store.load_preferences().unwrap();
    assert_eq!(prefs.width, 1300);
    assert_eq!(prefs.height, 900);
    assert_eq!(prefs.theme, "phosphor");
    assert!(prefs.voice_consent);
    assert_eq!(prefs.stt_language, "fa-IR");
    assert_eq!(prefs.voice_input_engine, "local");
    assert_eq!(prefs.tts_rate, 1.4);

    let mut newer = prefs.clone();
    newer.theme = "amber".into();
    store.save_preferences(&newer).unwrap();
    assert!(!store.import_legacy_desktop_json(&legacy).unwrap());
    assert_eq!(store.load_preferences().unwrap().theme, "amber");

    let mut invalid = legacy.clone();
    invalid.set_file_name("missing.json");
    let fresh = temp_db("prefs2");
    let store2 = SqliteStore::open(&fresh.1).unwrap();
    assert!(!store2.import_legacy_desktop_json(&invalid).unwrap());
    assert_eq!(
        store2.load_preferences().unwrap(),
        AppPreferences::default()
    );
    let serialized = AppPreferences::default().to_json_pretty();
    assert!(!serialized.contains("api_key"));
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(fresh.0).unwrap();
}

#[test]
fn invalid_rows_surface_storage_errors() {
    let (dir, db) = temp_db("invalid");
    let store = SqliteStore::open(&db).unwrap();
    let mut input = sample_new_extraction("bad-source");
    input.source_kind = "bogus".into();
    let created = store.create_extraction(&input).unwrap();
    let error = store.get_extraction(created.id).unwrap_err();
    assert!(error.to_string().contains("invalid extraction source"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn open_errors_are_reported_safely() {
    let (dir, db) = temp_db("badopen");
    let dir_as_db = dir.join("a-directory");
    std::fs::create_dir_all(&dir_as_db).unwrap();
    let error = SqliteStore::open(&dir_as_db).unwrap_err();
    assert!(error
        .to_string()
        .contains("Could not open the conversation database"));
    assert!(!Path::new(&db).exists());
    std::fs::remove_dir_all(dir).unwrap();
}
