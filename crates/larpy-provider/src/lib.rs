//! OpenAI-compatible provider adapters (TokenRouter route included).

pub mod openai_compatible;
pub mod redact;
pub mod sse;
pub mod tokenrouter;

pub use openai_compatible::{OpenAICompatibleProvider, ProviderConfig};
pub use redact::sanitize_detail;
pub use tokenrouter::{
    tokenrouter_provider, TokenRouterProvider, DEFAULT_TOKENROUTER_MODEL,
    TOKENROUTER_BASE_URL,
};
