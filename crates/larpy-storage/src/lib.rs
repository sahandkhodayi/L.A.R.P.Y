//! Local SQLite persistence for conversations, Reader pages and preferences.

pub mod migrations;
mod sqlite;

pub use migrations::{run_migrations, SCHEMA_VERSION};
pub use sqlite::SqliteStore;
