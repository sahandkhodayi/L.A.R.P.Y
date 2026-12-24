//! Operating-system credential storage interface.

use async_trait::async_trait;

use crate::config::SecretString;
use crate::error::LarpyError;

#[async_trait]
pub trait SecretStore: Send + Sync {
    /// Human-readable backend name ("environment", "Windows Credential Manager",
    /// "Secret Service", "memory", ...).
    fn backend_name(&self) -> &str;

    async fn get_api_key(&self) -> Result<Option<SecretString>, LarpyError>;
    async fn set_api_key(&self, key: &SecretString) -> Result<(), LarpyError>;
    async fn delete_api_key(&self) -> Result<(), LarpyError>;
}

/// Reads `LARPY_API_KEY` from a captured environment map (development/headless).
pub struct EnvSecretStore {
    key: Option<SecretString>,
}

impl EnvSecretStore {
    pub fn from_map(env: &std::collections::HashMap<String, String>) -> Self {
        let key = env
            .get("LARPY_API_KEY")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(SecretString::new);
        Self { key }
    }

    pub fn empty() -> Self {
        Self { key: None }
    }
}

impl std::fmt::Debug for EnvSecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvSecretStore")
            .field("configured", &self.key.is_some())
            .finish()
    }
}

#[async_trait]
impl SecretStore for EnvSecretStore {
    fn backend_name(&self) -> &str {
        "environment"
    }

    async fn get_api_key(&self) -> Result<Option<SecretString>, LarpyError> {
        Ok(self.key.clone())
    }

    async fn set_api_key(&self, _key: &SecretString) -> Result<(), LarpyError> {
        Err(LarpyError::Secret(
            "LARPY_API_KEY is managed by the environment and cannot be changed here.".into(),
        ))
    }

    async fn delete_api_key(&self) -> Result<(), LarpyError> {
        Err(LarpyError::Secret(
            "LARPY_API_KEY is managed by the environment and cannot be changed here.".into(),
        ))
    }
}
