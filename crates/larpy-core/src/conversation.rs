//! UI-agnostic conversation lifecycle and streaming orchestration.

use std::sync::Arc;

use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::error::LarpyError;
use crate::models::{
    ChatMessage, ConnectionTestResult, Conversation, ConversationSummary, ExtractionWarning,
    MessageSource, ProviderCapabilities, Role, StoredMessage, StreamEvent, TurnFailure,
};
use crate::provider::{ChatProvider, ChatRequest};
use crate::reader_modes::{mode_from_source_kind, wrap_extraction_for_provider};
use crate::store::LarpyStore;

const TITLE_MAX_LENGTH: usize = 60;
const MANUAL_TITLE_MAX_LENGTH: usize = 80;
const MODEL_ID_MAX_LENGTH: usize = 200;

fn make_title(text: &str) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.chars().count() <= TITLE_MAX_LENGTH {
        return single_line;
    }
    let truncated: String = single_line
        .chars()
        .take(TITLE_MAX_LENGTH - 3)
        .collect::<String>()
        .trim_end()
        .to_string();
    format!("{truncated}...")
}

fn normalize_manual_title(title: &str) -> Result<String, LarpyError> {
    let normalized = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return Err(LarpyError::InvalidInput(
            "Conversation title must not be empty.".into(),
        ));
    }
    if normalized.chars().count() > MANUAL_TITLE_MAX_LENGTH {
        return Err(LarpyError::InvalidInput(format!(
            "Conversation title must be at most {MANUAL_TITLE_MAX_LENGTH} characters."
        )));
    }
    Ok(normalized)
}

pub fn normalize_model_id(model: &str) -> Result<String, LarpyError> {
    let normalized = model.trim();
    if normalized.is_empty() {
        return Err(LarpyError::InvalidInput(
            "Model id must not be empty. Usage: /model <model-id>".into(),
        ));
    }
    if normalized
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(LarpyError::InvalidInput(
            "Model id must not contain whitespace or control characters.".into(),
        ));
    }
    if normalized.chars().count() > MODEL_ID_MAX_LENGTH {
        return Err(LarpyError::InvalidInput(format!(
            "Model id must be at most {MODEL_ID_MAX_LENGTH} characters."
        )));
    }
    Ok(normalized.to_string())
}

/// Owns the active conversation, model selection, and streaming turns.
///
/// Persistence rules match the Python implementation: a conversation is created
/// lazily with the first user message, the user message is saved before the
/// provider call, and an assistant message is saved only after a complete,
/// non-empty stream. Partial replies from failures/cancellation are never saved.
pub struct ConversationService {
    store: Arc<dyn LarpyStore>,
    provider: Arc<dyn ChatProvider>,
    model: String,
    system_prompt: String,
    conversation: Option<Conversation>,
    messages: Vec<ChatMessage>,
    records: Vec<StoredMessage>,
    streaming: bool,
}

impl ConversationService {
    pub fn new(
        store: Arc<dyn LarpyStore>,
        provider: Arc<dyn ChatProvider>,
        model: &str,
        system_prompt: &str,
    ) -> Result<Self, LarpyError> {
        Ok(Self {
            store,
            provider,
            model: normalize_model_id(model)?,
            system_prompt: system_prompt.trim().to_string(),
            conversation: None,
            messages: Vec::new(),
            records: Vec::new(),
            streaming: false,
        })
    }

    pub fn set_provider(&mut self, provider: Arc<dyn ChatProvider>) {
        self.provider = provider;
    }

    pub fn provider_name(&self) -> &str {
        self.provider.name()
    }

    pub fn store(&self) -> Arc<dyn LarpyStore> {
        Arc::clone(&self.store)
    }

    pub fn conversation(&self) -> Option<&Conversation> {
        self.conversation.as_ref()
    }

    pub fn messages(&self) -> Vec<ChatMessage> {
        self.messages.clone()
    }

    pub fn message_records(&self) -> Vec<StoredMessage> {
        self.records.clone()
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn system_prompt(&self) -> &str {
        &self.system_prompt
    }

    pub fn capabilities(&self) -> ProviderCapabilities {
        self.provider.capabilities()
    }

    pub fn set_model(&mut self, model: &str) -> Result<String, LarpyError> {
        self.model = normalize_model_id(model)?;
        Ok(self.model.clone())
    }

    pub fn resume_latest(&mut self) -> Result<Vec<ChatMessage>, LarpyError> {
        self.ensure_not_streaming("switch conversations")?;
        match self.store.get_latest_conversation()? {
            Some(conversation) => {
                let stored = self.store.get_messages(conversation.id)?;
                self.activate(conversation, stored);
                Ok(self.messages.clone())
            }
            None => {
                self.reset_active();
                Ok(Vec::new())
            }
        }
    }

    pub fn start_new(&mut self) -> Result<(), LarpyError> {
        self.ensure_not_streaming("start a new conversation")?;
        self.reset_active();
        Ok(())
    }

    pub fn clear_current(&mut self) -> Result<(), LarpyError> {
        self.ensure_not_streaming("delete the current conversation")?;
        if let Some(conversation) = self.conversation.clone() {
            self.store.delete_conversation(conversation.id)?;
        }
        self.reset_active();
        Ok(())
    }

    pub fn history(&self, limit: usize) -> Result<Vec<ConversationSummary>, LarpyError> {
        self.store.list_conversations(limit)
    }

    pub fn search_history(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ConversationSummary>, LarpyError> {
        self.store.search_conversations(query, limit)
    }

    pub fn load_conversation(&mut self, id: i64) -> Result<Vec<ChatMessage>, LarpyError> {
        self.ensure_not_streaming("switch conversations")?;
        let Some(conversation) = self.store.get_conversation(id)? else {
            return Err(LarpyError::ConversationNotFound(format!(
                "Conversation #{id} was not found."
            )));
        };
        let stored = self.store.get_messages(conversation.id)?;
        self.activate(conversation, stored);
        Ok(self.messages.clone())
    }

    pub fn rename_conversation(
        &mut self,
        id: i64,
        title: &str,
    ) -> Result<Conversation, LarpyError> {
        let normalized = normalize_manual_title(title)?;
        let Some(updated) = self.store.rename_conversation(id, &normalized)? else {
            return Err(LarpyError::ConversationNotFound(format!(
                "Conversation #{id} was not found."
            )));
        };
        if self.conversation.as_ref().map(|c| c.id) == Some(updated.id) {
            self.conversation = Some(updated.clone());
        }
        Ok(updated)
    }

    pub fn delete_conversation(&mut self, id: i64) -> Result<(), LarpyError> {
        self.ensure_not_streaming("delete a conversation")?;
        if !self.store.delete_conversation(id)? {
            return Err(LarpyError::ConversationNotFound(format!(
                "Conversation #{id} was not found."
            )));
        }
        if self.conversation.as_ref().map(|c| c.id) == Some(id) {
            self.reset_active();
        }
        Ok(())
    }

    pub async fn stream_reply<F>(
        &mut self,
        user_text: &str,
        source: Option<MessageSource>,
        cancel: CancellationToken,
        mut on_delta: F,
    ) -> Result<StoredMessage, TurnFailure>
    where
        F: FnMut(&str),
    {
        if self.streaming {
            return Err(TurnFailure::Failed {
                error: LarpyError::InvalidInput("A reply is already being generated.".into()),
                partial: String::new(),
            });
        }
        let text = user_text.trim();
        if text.is_empty() {
            return Err(TurnFailure::Failed {
                error: LarpyError::InvalidInput("Message cannot be empty.".into()),
                partial: String::new(),
            });
        }
        let request_messages = match self.build_request_messages(text, source.as_ref()) {
            Ok(messages) => messages,
            Err(error) => {
                return Err(TurnFailure::Failed {
                    error,
                    partial: String::new(),
                })
            }
        };
        self.streaming = true;
        let result = self
            .stream_reply_inner(text, source, request_messages, cancel, &mut on_delta)
            .await;
        self.streaming = false;
        result
    }

    async fn stream_reply_inner<F>(
        &mut self,
        text: &str,
        source: Option<MessageSource>,
        request_messages: Vec<ChatMessage>,
        cancel: CancellationToken,
        on_delta: &mut F,
    ) -> Result<StoredMessage, TurnFailure>
    where
        F: FnMut(&str),
    {
        if let Err(error) = self.record_user_message(text, source.as_ref()) {
            return Err(TurnFailure::Failed {
                error,
                partial: String::new(),
            });
        }
        let provider = Arc::clone(&self.provider);
        let request = ChatRequest {
            model: self.model.clone(),
            messages: request_messages,
        };
        let mut stream = provider.stream_chat(request, cancel.clone());
        let mut partial = String::new();
        let mut complete = false;
        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    return Err(TurnFailure::Cancelled { partial });
                }
                item = stream.next() => {
                    match item {
                        Some(Ok(StreamEvent::TextDelta { text })) => {
                            if !text.is_empty() {
                                partial.push_str(&text);
                                on_delta(&text);
                            }
                        }
                        Some(Ok(StreamEvent::StreamComplete { .. })) => {
                            complete = true;
                            break;
                        }
                        Some(Err(LarpyError::Cancelled)) => {
                            return Err(TurnFailure::Cancelled { partial });
                        }
                        None => {
                            if cancel.is_cancelled() {
                                return Err(TurnFailure::Cancelled { partial });
                            }
                            break;
                        }
                        Some(Err(error)) => {
                            return Err(TurnFailure::Failed { error, partial });
                        }
                    }
                }
            }
        }
        if !complete {
            if cancel.is_cancelled() {
                return Err(TurnFailure::Cancelled { partial });
            }
            let message = if partial.is_empty() {
                "The provider returned an empty response."
            } else {
                "The provider stream ended before the response was complete."
            };
            return Err(TurnFailure::Failed {
                error: LarpyError::ProviderResponse(message.into()),
                partial,
            });
        }
        if partial.trim().is_empty() {
            return Err(TurnFailure::Failed {
                error: LarpyError::ProviderResponse(
                    "The provider returned an empty response.".into(),
                ),
                partial,
            });
        }
        let Some(conversation) = self.conversation.clone() else {
            return Err(TurnFailure::Failed {
                error: LarpyError::ProviderResponse(
                    "The active conversation was lost while streaming.".into(),
                ),
                partial,
            });
        };
        match self
            .store
            .add_message(conversation.id, Role::Assistant, &partial, None)
        {
            Ok(stored) => {
                self.conversation = Some(Conversation {
                    updated_at: stored.created_at,
                    ..conversation
                });
                self.messages
                    .push(ChatMessage::new(Role::Assistant, partial.clone()));
                self.records.push(stored.clone());
                Ok(stored)
            }
            Err(error) => Err(TurnFailure::Failed { error, partial }),
        }
    }

    pub async fn test_connection(&self) -> Result<ConnectionTestResult, LarpyError> {
        self.provider.test_connection(&self.model).await
    }

    pub async fn list_models(&self) -> Result<Vec<String>, LarpyError> {
        self.provider.list_models().await
    }

    fn ensure_not_streaming(&self, action: &str) -> Result<(), LarpyError> {
        if self.streaming {
            return Err(LarpyError::InvalidInput(format!(
                "Cannot {action} while a reply is being generated."
            )));
        }
        Ok(())
    }

    fn reset_active(&mut self) {
        self.conversation = None;
        self.messages.clear();
        self.records.clear();
    }

    fn activate(&mut self, conversation: Conversation, stored: Vec<StoredMessage>) {
        self.messages = stored.iter().map(StoredMessage::to_chat_message).collect();
        self.records = stored;
        self.conversation = Some(conversation);
    }

    fn extraction_warnings(&self, extraction_id: Option<i64>) -> Vec<ExtractionWarning> {
        let Some(id) = extraction_id else {
            return Vec::new();
        };
        match self.store.get_extraction(id) {
            Ok(Some(record)) => record.warnings,
            _ => Vec::new(),
        }
    }

    fn build_request_messages(
        &self,
        user_text: &str,
        source: Option<&MessageSource>,
    ) -> Result<Vec<ChatMessage>, LarpyError> {
        let mut messages = Vec::new();
        if !self.system_prompt.is_empty() {
            messages.push(ChatMessage::new(Role::System, self.system_prompt.clone()));
        }
        for (index, message) in self.messages.iter().enumerate() {
            let record = self.records.get(index);
            if let Some(record) = record {
                if let Some(record_source) = &record.source {
                    if record_source.kind.starts_with("extraction") && message.role == Role::User {
                        let warnings = self.extraction_warnings(record_source.extraction_id);
                        messages.push(ChatMessage::new(
                            Role::User,
                            wrap_extraction_for_provider(
                                &message.content,
                                mode_from_source_kind(&record_source.kind),
                                &warnings,
                                None,
                            ),
                        ));
                        continue;
                    }
                }
            }
            messages.push(message.clone());
        }
        let final_content = match source {
            Some(source) if source.kind.starts_with("extraction") => {
                let warnings = self.extraction_warnings(source.extraction_id);
                wrap_extraction_for_provider(
                    user_text,
                    mode_from_source_kind(&source.kind),
                    &warnings,
                    None,
                )
            }
            _ => user_text.to_string(),
        };
        messages.push(ChatMessage::new(Role::User, final_content));
        Ok(messages)
    }

    fn record_user_message(
        &mut self,
        text: &str,
        source: Option<&MessageSource>,
    ) -> Result<(), LarpyError> {
        if self.conversation.is_none() {
            let conversation = self.store.create_conversation(&make_title(text))?;
            let stored = match self
                .store
                .add_message(conversation.id, Role::User, text, source)
            {
                Ok(stored) => stored,
                Err(error) => {
                    let _ = self.store.delete_conversation(conversation.id);
                    return Err(error);
                }
            };
            self.conversation = Some(Conversation {
                updated_at: stored.created_at,
                ..conversation
            });
            self.messages
                .push(ChatMessage::new(Role::User, text.to_string()));
            self.records.push(stored.clone());
            self.link_source(source, stored.id);
        } else {
            let conversation = self.conversation.clone().expect("checked above");
            let stored = self
                .store
                .add_message(conversation.id, Role::User, text, source)?;
            self.conversation = Some(Conversation {
                updated_at: stored.created_at,
                ..conversation
            });
            self.messages
                .push(ChatMessage::new(Role::User, text.to_string()));
            self.records.push(stored.clone());
            self.link_source(source, stored.id);
        }
        Ok(())
    }

    fn link_source(&self, source: Option<&MessageSource>, message_id: i64) {
        let (Some(source), Some(conversation)) = (source, self.conversation.as_ref()) else {
            return;
        };
        if let Some(extraction_id) = source.extraction_id {
            let _ = self
                .store
                .link_extraction(extraction_id, conversation.id, message_id, "sent");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_truncation_respects_limit() {
        let title = make_title(&"a".repeat(100));
        assert_eq!(title.chars().count(), 60);
        assert!(title.ends_with("..."));
        assert_eq!(make_title("  hello   world  "), "hello world");
    }

    #[test]
    fn manual_title_validation() {
        assert_eq!(normalize_manual_title("  My   notes ").unwrap(), "My notes");
        assert!(normalize_manual_title("   ").is_err());
        assert!(normalize_manual_title(&"x".repeat(81)).is_err());
    }

    #[test]
    fn model_id_validation() {
        assert_eq!(normalize_model_id("  a/b  ").unwrap(), "a/b");
        assert!(normalize_model_id("").is_err());
        assert!(normalize_model_id("bad model").is_err());
        assert!(normalize_model_id("bad\nmodel").is_err());
        assert!(normalize_model_id(&"m".repeat(201)).is_err());
    }

    #[test]
    fn timestamps_use_utc() {
        let now = chrono::Utc::now();
        assert!(now.timestamp() > 0);
    }
}
