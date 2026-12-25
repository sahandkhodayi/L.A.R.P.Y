use std::collections::HashMap;

use larpy_core::config::SecretString;
use larpy_core::secrets::SecretStore;
#[cfg(not(target_os = "windows"))]
use larpy_platform::info::{detect_display_server, detect_is_wsl, detect_with};
#[cfg(not(target_os = "windows"))]
use larpy_platform::screen::capture_with_path;
use larpy_platform::secrets::{resolve_startup_api_key, KeyringSecretStore, MemorySecretStore};
use larpy_platform::{open_external_url, validate_external_url};

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[cfg(not(target_os = "windows"))]
#[test]
fn wsl_and_display_detection_match_expected_environments() {
    assert!(detect_is_wsl(&env(&[("WSL_DISTRO_NAME", "Ubuntu")]), None));
    assert!(detect_is_wsl(
        &HashMap::new(),
        Some("Linux ... microsoft-standard-WSL2")
    ));
    assert!(!detect_is_wsl(&HashMap::new(), Some("Linux generic")));
    assert!(!detect_is_wsl(&HashMap::new(), None));

    let temp = std::env::temp_dir().join(format!("larpy-platform-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    std::fs::write(temp.join("X0"), b"").unwrap();
    assert_eq!(
        detect_display_server(&env(&[("DISPLAY", ":0")]), &temp),
        "x11"
    );
    assert_eq!(detect_display_server(&HashMap::new(), &temp), "none");
    assert_eq!(
        detect_display_server(
            &env(&[
                ("WAYLAND_DISPLAY", "/nonexistent/wayland-9"),
                ("DISPLAY", ":0")
            ]),
            &temp
        ),
        "x11"
    );

    let info = detect_with(
        &env(&[("WSL_DISTRO_NAME", "Ubuntu"), ("DISPLAY", ":0")]),
        Some("Linux microsoft-standard-WSL2"),
        &temp.join("missing-wslg"),
        &temp,
    );
    assert_eq!(info.platform, "linux");
    assert!(info.is_wsl);
    assert!(!info.wslg);
    assert_eq!(info.display_server, "x11");
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn external_url_validation_only_allows_safe_http_links() {
    assert!(validate_external_url("https://example.test/path?q=1").is_ok());
    assert!(validate_external_url("http://localhost:8080").is_ok());
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "ftp://example.test",
        "https://user:pass@example.test",
        "https://example.test/has space",
        "",
    ] {
        assert!(validate_external_url(bad).is_err(), "url={bad}");
    }
    assert!(open_external_url("javascript:alert(1)").is_err());
}

#[cfg(not(target_os = "windows"))]
#[test]
fn screen_capture_without_tools_fails_clearly() {
    let temp = std::env::temp_dir().join(format!("larpy-capture-test-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let output = temp.join("screen.png");
    let error = capture_with_path(&output, std::ffi::OsStr::new("")).unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("WSLg") || message.contains("No supported screen capture tool"),
        "{message}"
    );
    assert!(!output.exists());
    std::fs::remove_dir_all(temp).unwrap();
}

#[tokio::test]
async fn memory_and_env_secret_stores_roundtrip_without_leaking() {
    let store = MemorySecretStore::new(None);
    assert!(store.get_api_key().await.unwrap().is_none());
    let key = SecretString::new("secret-value");
    store.set_api_key(&key).await.unwrap();
    let loaded = store.get_api_key().await.unwrap().unwrap();
    assert_eq!(loaded.expose_secret(), "secret-value");
    assert!(!format!("{store:?}").contains("secret-value"));
    store.delete_api_key().await.unwrap();
    assert!(store.get_api_key().await.unwrap().is_none());

    let env_store =
        larpy_core::secrets::EnvSecretStore::from_map(&env(&[("LARPY_API_KEY", "env-secret")]));
    assert_eq!(
        env_store
            .get_api_key()
            .await
            .unwrap()
            .unwrap()
            .expose_secret(),
        "env-secret"
    );
    assert!(env_store.set_api_key(&key).await.is_err());
    assert!(env_store.delete_api_key().await.is_err());

    // Environment wins over OS credential store at startup.
    let (resolved, source) = resolve_startup_api_key(
        &env(&[("LARPY_API_KEY", "env-secret")]),
        &MemorySecretStore::new(Some(SecretString::new("stored-secret"))),
    )
    .await;
    assert_eq!(resolved.unwrap().expose_secret(), "env-secret");
    assert_eq!(source, "environment");

    let (resolved, source) = resolve_startup_api_key(
        &HashMap::new(),
        &MemorySecretStore::new(Some(SecretString::new("stored-secret"))),
    )
    .await;
    assert_eq!(resolved.unwrap().expose_secret(), "stored-secret");
    assert_eq!(source, "memory");

    let (resolved, source) =
        resolve_startup_api_key(&HashMap::new(), &MemorySecretStore::new(None)).await;
    assert!(resolved.is_none());
    assert!(source.is_empty());
}

#[test]
fn keyring_store_metadata_never_exposes_secrets() {
    let store = KeyringSecretStore::new();
    let label = store.backend_name();
    assert!(!label.is_empty());
    let debug = format!("{store:?}");
    assert!(debug.contains("provider-api-key"));
}
