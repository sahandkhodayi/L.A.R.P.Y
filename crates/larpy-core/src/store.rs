//! Persistence interface shared by conversation, Reader and preferences.

use crate::error::LarpyError;
use crate::models::{
    Conversation, ConversationSummary, ExtractionBlock, ExtractionRecord, ExtractionWarning,
    MessageSource, NewExtraction, Role, StoredMessage,
};
use crate::preferences::AppPreferences;

#[derive(Debug, Clone)]
pub struct ExtractionResultUpdate {
    pub markdown: String,
    pub blocks: Vec<ExtractionBlock>,
    pub warnings: Vec<ExtractionWarning>,
    pub ocr_engine: String,
    pub ocr_version: Option<String>,
    pub status: String,
}

pub trait LarpyStore: Send + Sync {
    // Conversations
    fn create_conversation(&self, title: &str) -> Result<Conversation, LarpyError>;
    fn get_conversation(&self, id: i64) -> Result<Option<Conversation>, LarpyError>;
    fn rename_conversation(&self, id: i64, title: &str)
        -> Result<Option<Conversation>, LarpyError>;
    fn get_latest_conversation(&self) -> Result<Option<Conversation>, LarpyError>;
    fn list_conversations(&self, limit: usize) -> Result<Vec<ConversationSummary>, LarpyError>;
    fn search_conversations(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ConversationSummary>, LarpyError>;
    fn add_message(
        &self,
        conversation_id: i64,
        role: Role,
        content: &str,
        source: Option<&MessageSource>,
    ) -> Result<StoredMessage, LarpyError>;
    fn get_messages(&self, conversation_id: i64) -> Result<Vec<StoredMessage>, LarpyError>;
    fn delete_conversation(&self, conversation_id: i64) -> Result<bool, LarpyError>;

    // Reader extractions
    fn create_extraction(&self, input: &NewExtraction) -> Result<ExtractionRecord, LarpyError>;
    fn get_extraction(&self, id: i64) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn get_extraction_by_capture_id(
        &self,
        capture_id: &str,
    ) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn list_extractions(&self, limit: usize) -> Result<Vec<ExtractionRecord>, LarpyError>;
    fn update_extraction_result(
        &self,
        id: i64,
        update: &ExtractionResultUpdate,
    ) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn update_extraction_markdown(
        &self,
        id: i64,
        markdown: &str,
        status: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn set_extraction_status(
        &self,
        id: i64,
        status: &str,
        markdown: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn set_extraction_image(
        &self,
        id: i64,
        image_path: Option<&str>,
        image_sha256: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn link_extraction(
        &self,
        id: i64,
        conversation_id: i64,
        message_id: i64,
        status: &str,
    ) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn delete_extraction(&self, id: i64) -> Result<Option<ExtractionRecord>, LarpyError>;
    fn clear_extractions(&self) -> Result<Vec<ExtractionRecord>, LarpyError>;

    // Preferences
    fn load_preferences(&self) -> Result<AppPreferences, LarpyError>;
    fn save_preferences(&self, preferences: &AppPreferences) -> Result<(), LarpyError>;
}
