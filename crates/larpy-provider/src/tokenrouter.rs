//! TokenRouter route defaults (OpenAI-compatible gateway).
//!
//! This is deliberately provider configuration, not hardcoded model logic:
//! both base URL and model remain configurable via settings/environment.

use std::time::Duration;

use larpy_core::config::SecretString;
use larpy_core::LarpyError;

use crate::openai_compatible::{OpenAICompatibleProvider, ProviderConfig};

pub const TOKENROUTER_BASE_URL: &str = "https://api.tokenrouter.com/v1";
pub const DEFAULT_TOKENROUTER_MODEL: &str = "deepseek/deepseek-v4.1-flash-1214-free";

/// OpenAI-compatible provider configured for TokenRouter.
pub type TokenRouterProvider = OpenAICompatibleProvider;

pub fn tokenrouter_provider(
    api_key: SecretString,
    timeout: Duration,
) -> Result<TokenRouterProvider, LarpyError> {
    OpenAICompatibleProvider::new(ProviderConfig {
        base_url: TOKENROUTER_BASE_URL.to_string(),
        api_key,
        timeout,
    })
}
