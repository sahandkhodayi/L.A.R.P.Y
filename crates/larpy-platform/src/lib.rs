//! Platform integration: credentials, screen capture, shell links, environment info.

pub mod external;
pub mod info;
pub mod screen;
pub mod secrets;

pub use external::{open_external_url, validate_external_url};
pub use info::{detect_platform_info, PlatformInfo};
pub use screen::{capture_fullscreen_png, screen_capture_info, ScreenCaptureInfo};
pub use secrets::{
    resolve_startup_api_key, KeyringSecretStore, MemorySecretStore,
};
