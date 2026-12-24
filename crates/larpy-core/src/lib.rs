//! Provider-neutral domain models, configuration, state and conversation logic.

pub mod config;
pub mod conversation;
pub mod error;
pub mod events;
pub mod memory;
pub mod models;
pub mod preferences;
pub mod provider;
pub mod reader_modes;
pub mod secrets;
pub mod state;
pub mod store;

pub use config::{
    default_base_url, default_model, default_system_prompt, load_dotenv_into, validate_base_url,
    SecretString, Settings, DEFAULT_HOTKEY, DEFAULT_REQUEST_TIMEOUT,
};
pub use conversation::ConversationService;
pub use error::LarpyError;
pub use models::{
    ChatMessage, ConnectionTestResult, Conversation, ConversationSummary, ExtractionBlock,
    ExtractionRecord, ExtractionStatus, ExtractionWarning, MessageSource, NewExtraction,
    ProviderCapabilities, ReaderMode, Role, StoredMessage, StreamEvent, TurnFailure,
};
pub use preferences::AppPreferences;
pub use provider::{ChatProvider, ChatRequest, ProviderStream, UnconfiguredProvider};
pub use state::AssistantState;
pub use store::{ExtractionResultUpdate, LarpyStore};
