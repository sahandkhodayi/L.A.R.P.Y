//! Provider-independent chat interface.

use std::pin::Pin;

use async_trait::async_trait;
use futures_util::Stream;
use tokio_util::sync::CancellationToken;

use crate::error::LarpyError;
use crate::models::{
    ChatMessage, ConnectionTestResult, ProviderCapabilities, StreamEvent,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
}

pub type ProviderStream =
    Pin<Box<dyn Stream<Item = Result<StreamEvent, LarpyError>> + Send + 'static>>;

#[async_trait]
pub trait ChatProvider: Send + Sync {
    fn name(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    fn stream_chat(&self, request: ChatRequest, cancel: CancellationToken) -> ProviderStream;
    async fn test_connection(&self, model: &str) -> Result<ConnectionTestResult, LarpyError>;
    async fn list_models(&self) -> Result<Vec<String>, LarpyError>;
}

/// Placeholder provider used before an API key is configured.
#[derive(Debug, Default)]
pub struct UnconfiguredProvider;

#[async_trait]
impl ChatProvider for UnconfiguredProvider {
    fn name(&self) -> &str {
        "unconfigured"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities::text_only_streaming()
    }

    fn stream_chat(&self, _request: ChatRequest, _cancel: CancellationToken) -> ProviderStream {
        Box::pin(futures_util::stream::once(async {
            Err(LarpyError::Config(
                "API key is not configured. Add it in Settings or set LARPY_API_KEY.".into(),
            ))
        }))
    }

    async fn test_connection(&self, _model: &str) -> Result<ConnectionTestResult, LarpyError> {
        Err(LarpyError::Config(
            "API key is not configured. Add it in Settings or set LARPY_API_KEY.".into(),
        ))
    }

    async fn list_models(&self) -> Result<Vec<String>, LarpyError> {
        Err(LarpyError::Config(
            "API key is not configured. Add it in Settings or set LARPY_API_KEY.".into(),
        ))
    }
}
