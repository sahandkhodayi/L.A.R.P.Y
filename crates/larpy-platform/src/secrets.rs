//! OS credential storage: Windows Credential Manager / Linux Secret Service,
//! plus environment and in-memory stores for development, headless use and tests.

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use larpy_core::config::SecretString;
use larpy_core::secrets::{EnvSecretStore, SecretStore};
use larpy_core::LarpyError;

const KEYRING_SERVICE: &str = "L.A.R.P.Y.";
const KEYRING_ACCOUNT: &str = "provider-api-key";

/// Native OS credential store backed by the `keyring` crate.
pub struct KeyringSecretStore {
    service: String,
    account: String,
}

impl KeyringSecretStore {
    pub fn new() -> Self {
        Self {
            service: KEYRING_SERVICE.to_string(),
            account: KEYRING_ACCOUNT.to_string(),
        }
    }

    pub fn with_names(service: impl Into<String>, account: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry, LarpyError> {
        keyring::Entry::new(&self.service, &self.account).map_err(|error| {
            LarpyError::Secret(format!(
                "Could not access the OS credential store: {}",
                safe_keyring_error(&error)
            ))
        })
    }
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for KeyringSecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyringSecretStore")
            .field("service", &self.service)
            .field("account", &self.account)
            .finish()
    }
}

fn safe_keyring_error(error: &keyring::Error) -> String {
    match error {
        keyring::Error::NoEntry => "no stored credential".into(),
        keyring::Error::PlatformFailure(inner) => format!("platform failure: {inner}"),
        keyring::Error::NoStorageAccess(inner) => format!("credential storage unavailable: {inner}"),
        keyring::Error::BadEncoding(_) => "stored credential encoding is invalid".into(),
        keyring::Error::TooLong(_, _) => "credential is too long for the OS store".into(),
        keyring::Error::Invalid(_attribute, reason) => {
            format!("invalid credential attribute: {reason}")
        }
        keyring::Error::Ambiguous(_) => "credential matched multiple entries".into(),
        other => format!("{other}"),
    }
}

#[cfg(target_os = "windows")]
const KEYRING_BACKEND_NAME: &str = "Windows Credential Manager";
#[cfg(target_os = "linux")]
const KEYRING_BACKEND_NAME: &str = "Linux Secret Service";
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
const KEYRING_BACKEND_NAME: &str = "OS credential store";

#[async_trait]
impl SecretStore for KeyringSecretStore {
    fn backend_name(&self) -> &str {
        KEYRING_BACKEND_NAME
    }

    async fn get_api_key(&self) -> Result<Option<SecretString>, LarpyError> {
        let entry = self.entry()?;
        match entry.get_password() {
            Ok(password) => {
                let trimmed = password.trim();
                if trimmed.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(SecretString::new(trimmed)))
                }
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(LarpyError::Secret(format!(
                "Could not read the API key from {}: {}",
                self.backend_name(),
                safe_keyring_error(&error)
            ))),
        }
    }

    async fn set_api_key(&self, key: &SecretString) -> Result<(), LarpyError> {
        let entry = self.entry()?;
        entry
            .set_password(key.expose_secret())
            .map_err(|error| {
                LarpyError::Secret(format!(
                    "Could not store the API key in {}: {}",
                    self.backend_name(),
                    safe_keyring_error(&error)
                ))
            })
    }

    async fn delete_api_key(&self) -> Result<(), LarpyError> {
        let entry = self.entry()?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(LarpyError::Secret(format!(
                "Could not remove the API key from {}: {}",
                self.backend_name(),
                safe_keyring_error(&error)
            ))),
        }
    }
}

/// In-memory secret store for tests and ephemeral sessions.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    key: Mutex<Option<SecretString>>,
}

impl MemorySecretStore {
    pub fn new(initial: Option<SecretString>) -> Self {
        Self {
            key: Mutex::new(initial),
        }
    }
}

#[async_trait]
impl SecretStore for MemorySecretStore {
    fn backend_name(&self) -> &str {
        "memory"
    }

    async fn get_api_key(&self) -> Result<Option<SecretString>, LarpyError> {
        Ok(self
            .key
            .lock()
            .map_err(|_| LarpyError::Secret("The secret store lock was poisoned.".into()))?
            .clone())
    }

    async fn set_api_key(&self, key: &SecretString) -> Result<(), LarpyError> {
        *self
            .key
            .lock()
            .map_err(|_| LarpyError::Secret("The secret store lock was poisoned.".into()))? =
            Some(key.clone());
        Ok(())
    }

    async fn delete_api_key(&self) -> Result<(), LarpyError> {
        *self
            .key
            .lock()
            .map_err(|_| LarpyError::Secret("The secret store lock was poisoned.".into()))? =
            None;
        Ok(())
    }
}

/// Startup key resolution: environment first (development/headless), then the
/// OS credential store. Returns the key and its non-secret source label.
pub async fn resolve_startup_api_key(
    env: &HashMap<String, String>,
    keyring: &dyn SecretStore,
) -> (Option<SecretString>, String) {
    let env_store = EnvSecretStore::from_map(env);
    if let Ok(Some(key)) = env_store.get_api_key().await {
        return (Some(key), "environment".to_string());
    }
    match keyring.get_api_key().await {
        Ok(Some(key)) => (Some(key), keyring.backend_name().to_string()),
        _ => (None, String::new()),
    }
}
