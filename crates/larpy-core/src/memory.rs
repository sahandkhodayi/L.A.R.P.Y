//! In-memory `LarpyStore` implementation used by tests and headless previews.

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::Utc;

use crate::error::LarpyError;
use crate::models::{
    Conversation, ConversationSummary, ExtractionRecord, MessageSource, NewExtraction, Role,
    StoredMessage,
};
use crate::preferences::AppPreferences;
use crate::store::{ExtractionResultUpdate, LarpyStore};

#[derive(Debug, Default)]
struct MemoryState {
    next_conversation_id: i64,
    next_message_id: i64,
    next_extraction_id: i64,
    conversations: Vec<Conversation>,
    messages: Vec<StoredMessage>,
    extractions: Vec<ExtractionRecord>,
    preferences: AppPreferences,
}

#[derive(Debug, Default)]
pub struct MemoryStore {
    state: Mutex<MemoryState>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, MemoryState>, LarpyError> {
        self.state
            .lock()
            .map_err(|_| LarpyError::Storage("The in-memory store lock was poisoned.".into()))
    }
}

impl LarpyStore for MemoryStore {
    fn create_conversation(&self, title: &str) -> Result<Conversation, LarpyError> {
        let mut state = self.lock()?;
        state.next_conversation_id += 1;
        let now = Utc::now();
        let conversation = Conversation {
            id: state.next_conversation_id,
            title: title.to_string(),
            created_at: now,
            updated_at: now,
        };
        state.conversations.push(conversation.clone());
        Ok(conversation)
    }

    fn get_conversation(&self, id: i64) -> Result<Option<Conversation>, LarpyError> {
        let state = self.lock()?;
        Ok(state.conversations.iter().find(|c| c.id == id).cloned())
    }

    fn rename_conversation(
        &self,
        id: i64,
        title: &str,
    ) -> Result<Option<Conversation>, LarpyError> {
        let mut state = self.lock()?;
        let Some(conversation) = state.conversations.iter_mut().find(|c| c.id == id) else {
            return Ok(None);
        };
        conversation.title = title.to_string();
        Ok(Some(conversation.clone()))
    }

    fn get_latest_conversation(&self) -> Result<Option<Conversation>, LarpyError> {
        let state = self.lock()?;
        Ok(state
            .conversations
            .iter()
            .max_by_key(|c| (c.updated_at, c.id))
            .cloned())
    }

    fn list_conversations(&self, limit: usize) -> Result<Vec<ConversationSummary>, LarpyError> {
        let state = self.lock()?;
        let mut conversations = state.conversations.clone();
        conversations.sort_by_key(|a| std::cmp::Reverse((a.updated_at, a.id)));
        Ok(conversations
            .into_iter()
            .take(limit.max(1))
            .map(|conversation| {
                let message_count = state
                    .messages
                    .iter()
                    .filter(|m| m.conversation_id == conversation.id)
                    .count() as u32;
                ConversationSummary {
                    conversation,
                    message_count,
                }
            })
            .collect())
    }

    fn search_conversations(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ConversationSummary>, LarpyError> {
        let text = query.trim().to_lowercase();
        if text.is_empty() {
            return self.list_conversations(limit);
        }
        let state = self.lock()?;
        let mut conversations = state.conversations.clone();
        conversations.sort_by_key(|a| std::cmp::Reverse((a.updated_at, a.id)));
        Ok(conversations
            .into_iter()
            .filter(|conversation| {
                conversation.title.to_lowercase().contains(&text)
                    || state.messages.iter().any(|message| {
                        message.conversation_id == conversation.id
                            && message.content.to_lowercase().contains(&text)
                    })
            })
            .take(limit.max(1))
            .map(|conversation| {
                let message_count = state
                    .messages
                    .iter()
                    .filter(|m| m.conversation_id == conversation.id)
                    .count() as u32;
                ConversationSummary {
                    conversation,
                    message_count,
                }
            })
            .collect())
    }

    fn add_message(
        &self,
        conversation_id: i64,
        role: Role,
        content: &str,
        source: Option<&MessageSource>,
    ) -> Result<StoredMessage, LarpyError> {
        let mut state = self.lock()?;
        if !state.conversations.iter().any(|c| c.id == conversation_id) {
            return Err(LarpyError::ConversationNotFound(format!(
                "Conversation {conversation_id} does not exist."
            )));
        }
        state.next_message_id += 1;
        let now = Utc::now();
        let message = StoredMessage {
            id: state.next_message_id,
            conversation_id,
            role,
            content: content.to_string(),
            created_at: now,
            source: source.cloned(),
        };
        state.messages.push(message.clone());
        if let Some(conversation) = state
            .conversations
            .iter_mut()
            .find(|c| c.id == conversation_id)
        {
            conversation.updated_at = now;
        }
        Ok(message)
    }

    fn get_messages(&self, conversation_id: i64) -> Result<Vec<StoredMessage>, LarpyError> {
        let state = self.lock()?;
        Ok(state
            .messages
            .iter()
            .filter(|m| m.conversation_id == conversation_id)
            .cloned()
            .collect())
    }

    fn delete_conversation(&self, conversation_id: i64) -> Result<bool, LarpyError> {
        let mut state = self.lock()?;
        let before = state.conversations.len();
        state.conversations.retain(|c| c.id != conversation_id);
        state
            .messages
            .retain(|m| m.conversation_id != conversation_id);
        for extraction in &mut state.extractions {
            if extraction.conversation_id == Some(conversation_id) {
                extraction.conversation_id = None;
                extraction.message_id = None;
            }
        }
        Ok(state.conversations.len() != before)
    }

    fn create_extraction(&self, input: &NewExtraction) -> Result<ExtractionRecord, LarpyError> {
        let mut state = self.lock()?;
        if state
            .extractions
            .iter()
            .any(|e| e.capture_id == input.capture_id)
        {
            return Err(LarpyError::Storage(
                "An extraction with this capture id already exists.".into(),
            ));
        }
        state.next_extraction_id += 1;
        let now = Utc::now();
        let record = ExtractionRecord {
            id: state.next_extraction_id,
            capture_id: input.capture_id.clone(),
            conversation_id: None,
            message_id: None,
            created_at: now,
            updated_at: now,
            captured_at: input.captured_at,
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
        };
        state.extractions.push(record.clone());
        Ok(record)
    }

    fn get_extraction(&self, id: i64) -> Result<Option<ExtractionRecord>, LarpyError> {
        let state = self.lock()?;
        Ok(state.extractions.iter().find(|e| e.id == id).cloned())
    }

    fn get_extraction_by_capture_id(
        &self,
        capture_id: &str,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let state = self.lock()?;
        Ok(state
            .extractions
            .iter()
            .find(|e| e.capture_id == capture_id)
            .cloned())
    }

    fn list_extractions(&self, limit: usize) -> Result<Vec<ExtractionRecord>, LarpyError> {
        let state = self.lock()?;
        let mut extractions = state.extractions.clone();
        extractions.sort_by_key(|a| std::cmp::Reverse((a.updated_at, a.id)));
        extractions.truncate(limit.clamp(1, 200));
        Ok(extractions)
    }

    fn update_extraction_result(
        &self,
        id: i64,
        update: &ExtractionResultUpdate,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let mut state = self.lock()?;
        let Some(record) = state.extractions.iter_mut().find(|e| e.id == id) else {
            return Ok(None);
        };
        record.markdown = update.markdown.clone();
        record.blocks = update.blocks.clone();
        record.warnings = update.warnings.clone();
        record.ocr_engine = update.ocr_engine.clone();
        record.ocr_version = update.ocr_version.clone();
        record.status = update.status.clone();
        record.updated_at = Utc::now();
        Ok(Some(record.clone()))
    }

    fn update_extraction_markdown(
        &self,
        id: i64,
        markdown: &str,
        status: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let mut state = self.lock()?;
        let Some(record) = state.extractions.iter_mut().find(|e| e.id == id) else {
            return Ok(None);
        };
        record.markdown = markdown.to_string();
        if let Some(status) = status {
            record.status = status.to_string();
        }
        record.updated_at = Utc::now();
        Ok(Some(record.clone()))
    }

    fn set_extraction_status(
        &self,
        id: i64,
        status: &str,
        markdown: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let mut state = self.lock()?;
        let Some(record) = state.extractions.iter_mut().find(|e| e.id == id) else {
            return Ok(None);
        };
        record.status = status.to_string();
        if let Some(markdown) = markdown {
            record.markdown = markdown.to_string();
        }
        record.updated_at = Utc::now();
        Ok(Some(record.clone()))
    }

    fn set_extraction_image(
        &self,
        id: i64,
        image_path: Option<&str>,
        image_sha256: Option<&str>,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let mut state = self.lock()?;
        let Some(record) = state.extractions.iter_mut().find(|e| e.id == id) else {
            return Ok(None);
        };
        record.image_path = image_path.map(str::to_string);
        if image_path.is_some() {
            record.image_sha256 = image_sha256.map(str::to_string);
        }
        record.updated_at = Utc::now();
        Ok(Some(record.clone()))
    }

    fn link_extraction(
        &self,
        id: i64,
        conversation_id: i64,
        message_id: i64,
        status: &str,
    ) -> Result<Option<ExtractionRecord>, LarpyError> {
        let mut state = self.lock()?;
        let Some(record) = state.extractions.iter_mut().find(|e| e.id == id) else {
            return Ok(None);
        };
        record.conversation_id = Some(conversation_id);
        record.message_id = Some(message_id);
        record.status = status.to_string();
        record.updated_at = Utc::now();
        Ok(Some(record.clone()))
    }

    fn delete_extraction(&self, id: i64) -> Result<Option<ExtractionRecord>, LarpyError> {
        let mut state = self.lock()?;
        let Some(index) = state.extractions.iter().position(|e| e.id == id) else {
            return Ok(None);
        };
        Ok(Some(state.extractions.remove(index)))
    }

    fn clear_extractions(&self) -> Result<Vec<ExtractionRecord>, LarpyError> {
        let mut state = self.lock()?;
        Ok(std::mem::take(&mut state.extractions))
    }

    fn load_preferences(&self) -> Result<AppPreferences, LarpyError> {
        Ok(self.lock()?.preferences.clone().validated())
    }

    fn save_preferences(&self, preferences: &AppPreferences) -> Result<(), LarpyError> {
        self.lock()?.preferences = preferences.clone().validated();
        Ok(())
    }
}

/// Convenience helper for building an environment map in tests.
pub fn env_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}
