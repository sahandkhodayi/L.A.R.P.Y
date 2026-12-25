use std::collections::HashMap;

use larpy_core::config::{
    load_dotenv_into, parse_timeout, validate_base_url, SecretString, Settings, DEFAULT_BASE_URL,
    DEFAULT_HOTKEY, DEFAULT_MODEL, DEFAULT_REQUEST_TIMEOUT, DEFAULT_SYSTEM_PROMPT,
};
use larpy_core::memory::env_map;
use larpy_core::preferences::AppPreferences;
use larpy_core::LarpyError;

fn make_env(overrides: &[(&str, &str)]) -> HashMap<String, String> {
    let mut env = env_map(&[("LARPY_API_KEY", "test-key-value")]);
    for (key, value) in overrides {
        env.insert(key.to_string(), value.to_string());
    }
    env
}

#[test]
fn defaults_from_env() {
    let settings = Settings::from_env_map(&make_env(&[])).unwrap();
    assert_eq!(settings.provider(), "openai_compatible");
    assert_eq!(settings.base_url(), DEFAULT_BASE_URL);
    assert_eq!(DEFAULT_BASE_URL, "https://api.tokenrouter.com/v1");
    assert_eq!(settings.model(), DEFAULT_MODEL);
    assert_eq!(DEFAULT_MODEL, "deepseek/deepseek-v4.1-flash-1214-free");
    assert_eq!(settings.api_key().expose_secret(), "test-key-value");
    assert_eq!(settings.request_timeout(), DEFAULT_REQUEST_TIMEOUT);
    assert_eq!(settings.request_timeout(), 60.0);
    assert_eq!(settings.system_prompt(), DEFAULT_SYSTEM_PROMPT.trim());
    assert!(settings.system_prompt().contains("L.A.R.P.Y."));
    assert_eq!(settings.hotkey(), DEFAULT_HOTKEY);
    assert_eq!(settings.hotkey(), "Ctrl+Shift+Space");
    assert!(settings.vision_provider().is_none());
    assert!(settings.vision_model().is_none());
}

#[test]
fn custom_values_and_normalization() {
    let settings = Settings::from_env_map(&make_env(&[
        ("LARPY_API_KEY", "  test-key-value  "),
        ("LARPY_PROVIDER", " OpenAI_Compatible "),
        ("LARPY_BASE_URL", " https://example.test/api/v1/ "),
        ("LARPY_MODEL", "  provider/model-x  "),
        ("LARPY_DB_PATH", "~/custom/larpy.db"),
        ("LARPY_REQUEST_TIMEOUT", " 12.5 "),
        ("LARPY_SYSTEM_PROMPT", "  Be terse.  "),
        ("LARPY_HOTKEY", "  Ctrl+Alt+L  "),
    ]))
    .unwrap();
    assert_eq!(settings.provider(), "openai_compatible");
    assert_eq!(settings.base_url(), "https://example.test/api/v1");
    assert_eq!(settings.model(), "provider/model-x");
    assert_eq!(settings.api_key().expose_secret(), "test-key-value");
    assert!(settings.db_path().ends_with("custom/larpy.db"));
    assert_eq!(settings.request_timeout(), 12.5);
    assert_eq!(settings.system_prompt(), "Be terse.");
    assert_eq!(settings.hotkey(), "Ctrl+Alt+L");
}

#[test]
fn empty_system_prompt_disables_it() {
    let settings = Settings::from_env_map(&make_env(&[("LARPY_SYSTEM_PROMPT", "")])).unwrap();
    assert!(settings.system_prompt().is_empty());
}

#[test]
fn optional_vision_configuration_is_validated_but_disabled_by_default() {
    let settings = Settings::from_env_map(&make_env(&[
        ("LARPY_VISION_PROVIDER", " OpenAI_Compatible "),
        ("LARPY_VISION_MODEL", " provider/vision-model "),
    ]))
    .unwrap();
    assert_eq!(settings.vision_provider(), Some("openai_compatible"));
    assert_eq!(settings.vision_model(), Some("provider/vision-model"));

    let empty = Settings::from_env_map(&make_env(&[
        ("LARPY_VISION_PROVIDER", ""),
        ("LARPY_VISION_MODEL", ""),
    ]))
    .unwrap();
    assert!(empty.vision_provider().is_none() && empty.vision_model().is_none());

    let error =
        Settings::from_env_map(&make_env(&[("LARPY_VISION_PROVIDER", "openai_compatible")]))
            .unwrap_err();
    assert!(error.to_string().contains("Set both LARPY_VISION_PROVIDER"));
    let error = Settings::from_env_map(&make_env(&[(
        "LARPY_VISION_MODEL",
        "provider/vision-model",
    )]))
    .unwrap_err();
    assert!(error.to_string().contains("Set both LARPY_VISION_PROVIDER"));
    let error = Settings::from_env_map(&make_env(&[
        ("LARPY_VISION_PROVIDER", "bogus"),
        ("LARPY_VISION_MODEL", "provider/vision-model"),
    ]))
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("Unsupported LARPY_VISION_PROVIDER"));
    let error = Settings::from_env_map(&make_env(&[
        ("LARPY_VISION_PROVIDER", "openai_compatible"),
        ("LARPY_VISION_MODEL", "bad model"),
    ]))
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("LARPY_MODEL must not contain whitespace"));
}

#[test]
fn http_loopback_base_urls_are_allowed() {
    let cases = [
        ("http://localhost:11434/v1/", "http://localhost:11434/v1"),
        ("http://LOCALHOST:1234/v1", "http://LOCALHOST:1234/v1"),
        ("http://127.0.0.1:8080/v1", "http://127.0.0.1:8080/v1"),
        ("http://127.0.0.2/v1", "http://127.0.0.2/v1"),
        ("http://127.1.2.3/v1", "http://127.1.2.3/v1"),
        ("http://[::1]:11434/v1/", "http://[::1]:11434/v1"),
        ("http://[0:0:0:0:0:0:0:1]/v1", "http://[0:0:0:0:0:0:0:1]/v1"),
    ];
    for (raw, expected) in cases {
        let settings = Settings::from_env_map(&make_env(&[("LARPY_BASE_URL", raw)])).unwrap();
        assert_eq!(settings.base_url(), expected, "raw={raw}");
    }
}

#[test]
fn plain_http_remote_and_ipv4_mapped_ipv6_urls_are_rejected() {
    let rejected = [
        "http://api.tokenrouter.com/v1",
        "http://example.test/v1",
        "http://localhost.evil.test/v1",
        "http://127.0.0.1.evil.test/v1",
        "http://10.0.0.1/v1",
        "http://192.168.1.20/v1",
        "http://0.0.0.0/v1",
        "http://[::ffff:127.0.0.1]/v1",
        "http://[::ffff:7f00:1]/v1",
        "http://[0:0:0:0:0:ffff:7f00:1]/v1",
        "http://[::ffff:192.168.1.1]/v1",
        "http://[2001:db8::1]/v1",
        "http://2130706433/v1",
        "http://localhost./v1",
    ];
    for url in rejected {
        let error = Settings::from_env_map(&make_env(&[("LARPY_BASE_URL", url)])).unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("LARPY_BASE_URL"),
            "url={url} msg={message}"
        );
        assert!(message.contains("https://"), "url={url} msg={message}");
    }
}

#[test]
fn https_base_urls_are_allowed_for_any_valid_host() {
    for url in [
        "https://api.tokenrouter.com/v1",
        "https://example.test:8443/v1",
        "https://[2001:db8::1]/v1",
        "https://localhost:8443/v1",
        "https://127.0.0.1:8443/v1",
    ] {
        let settings = Settings::from_env_map(&make_env(&[("LARPY_BASE_URL", url)])).unwrap();
        assert_eq!(settings.base_url(), url);
    }
}

#[test]
fn invalid_configuration_raises_safe_errors() {
    let cases: &[(&str, &str, &str)] = &[
        ("LARPY_API_KEY", "", "LARPY_API_KEY"),
        ("LARPY_API_KEY", "   ", "LARPY_API_KEY"),
        ("LARPY_API_KEY", "key with space", "LARPY_API_KEY"),
        ("LARPY_API_KEY", "key\ninjected", "LARPY_API_KEY"),
        ("LARPY_PROVIDER", "bogus", "LARPY_PROVIDER"),
        ("LARPY_BASE_URL", "ftp://example.test/v1", "LARPY_BASE_URL"),
        ("LARPY_BASE_URL", "not-a-url", "LARPY_BASE_URL"),
        ("LARPY_BASE_URL", "https://", "LARPY_BASE_URL"),
        (
            "LARPY_BASE_URL",
            "https://user:pass@example.test/v1",
            "credentials",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test/v1?x=1",
            "LARPY_BASE_URL",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test/v1#frag",
            "LARPY_BASE_URL",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test/v1?",
            "LARPY_BASE_URL",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test/v1#",
            "LARPY_BASE_URL",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test:0/v1",
            "LARPY_BASE_URL",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test:/v1",
            "LARPY_BASE_URL",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test:65536/v1",
            "LARPY_BASE_URL",
        ),
        ("LARPY_BASE_URL", "http://localhost:0/v1", "LARPY_BASE_URL"),
        ("LARPY_BASE_URL", "http://[::1]:/v1", "LARPY_BASE_URL"),
        (
            "LARPY_BASE_URL",
            "http://localhost%2f.evil.test/v1",
            "https://",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test/v 1",
            "LARPY_BASE_URL",
        ),
        (
            "LARPY_BASE_URL",
            "https://example.test:abc/v1",
            "LARPY_BASE_URL",
        ),
        ("LARPY_MODEL", "", "LARPY_MODEL"),
        ("LARPY_MODEL", "  ", "LARPY_MODEL"),
        ("LARPY_MODEL", "model with space", "LARPY_MODEL"),
        ("LARPY_MODEL", "model\nname", "LARPY_MODEL"),
        ("LARPY_REQUEST_TIMEOUT", "abc", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_REQUEST_TIMEOUT", "0", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_REQUEST_TIMEOUT", "-5", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_REQUEST_TIMEOUT", "nan", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_REQUEST_TIMEOUT", "inf", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_REQUEST_TIMEOUT", "601", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_REQUEST_TIMEOUT", "", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_HOTKEY", "", "LARPY_HOTKEY"),
        ("LARPY_HOTKEY", "   ", "LARPY_HOTKEY"),
        ("LARPY_HOTKEY", "Ctrl+\nA", "LARPY_HOTKEY"),
    ];
    for (key, value, expected) in cases {
        let mut env = make_env(&[]);
        env.insert(key.to_string(), value.to_string());
        let error = Settings::from_env_map(&env).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "key={key} value={value:?} error={error}"
        );
    }
    let mut env = make_env(&[]);
    env.insert("LARPY_MODEL".into(), "m".repeat(201));
    assert!(Settings::from_env_map(&env)
        .unwrap_err()
        .to_string()
        .contains("LARPY_MODEL"));
    let mut env = make_env(&[]);
    env.insert("LARPY_HOTKEY".into(), "k".repeat(65));
    assert!(Settings::from_env_map(&env)
        .unwrap_err()
        .to_string()
        .contains("LARPY_HOTKEY"));
}

#[test]
fn missing_api_key_message_is_safe_and_settings_debug_redacts_secret() {
    let error = Settings::from_env_map(&HashMap::new()).unwrap_err();
    let message = error.to_string();
    assert!(message.contains("LARPY_API_KEY"));
    assert!(message.contains(".env.example"));

    let settings =
        Settings::from_env_map(&make_env(&[("LARPY_API_KEY", "very-secret-api-key")])).unwrap();
    let rendered = format!("{settings:?}");
    assert!(!rendered.contains("very-secret-api-key"));
    assert!(!rendered.contains("api_key"));
    assert!(rendered.contains("deepseek/deepseek-v4.1-flash-1214-free"));
    assert!(format!("{:?}", SecretString::new("shh")).contains("REDACTED"));
}

#[test]
fn settings_allow_missing_key_only_for_desktop_bootstrap() {
    let mut env = make_env(&[]);
    env.remove("LARPY_API_KEY");
    assert!(Settings::from_env_map(&env).is_err());
    let settings = Settings::from_env_map_allow_missing_key(&env).unwrap();
    assert!(!settings.has_api_key());
    assert_eq!(settings.model(), DEFAULT_MODEL);
}

#[test]
fn direct_construction_and_helpers_validate() {
    let settings = Settings::new(" key ", "https://example.test/v1/", " m1 ").unwrap();
    assert_eq!(settings.api_key().expose_secret(), "key");
    assert_eq!(settings.base_url(), "https://example.test/v1");
    assert_eq!(settings.model(), "m1");
    assert!(Settings::new("key", "http://example.test/v1", "m").is_err());
    assert!(parse_timeout("nan").is_err());
    assert!(parse_timeout("inf").is_err());
    assert!(parse_timeout("600").is_ok());
    assert!(validate_base_url("https://example.test/v1/").is_ok());
    let updated = settings
        .with_provider_config("https://other.test/v1", "m2")
        .unwrap();
    assert_eq!(updated.model(), "m2");
    let keyed = updated
        .with_api_key(SecretString::new("new-secret-key"))
        .unwrap();
    assert_eq!(keyed.api_key().expose_secret(), "new-secret-key");
}

#[test]
fn dotenv_loader_matches_python_behavior() {
    let temp = std::env::temp_dir().join(format!("larpy-dotenv-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let path = temp.join(".env");
    std::fs::write(
        &path,
        "\u{feff}# comment\n\nLARPY_API_KEY=from-file\nexport LARPY_MODEL='model/quoted'\nLARPY_BASE_URL=\"https://example.test/v1\"\nLARPY_SYSTEM_PROMPT=value=with=equals\n",
    )
    .unwrap();
    let mut env = HashMap::new();
    env.insert("LARPY_API_KEY".to_string(), "already-set".to_string());
    load_dotenv_into(&path, &mut env).unwrap();
    assert_eq!(env["LARPY_API_KEY"], "already-set");
    assert_eq!(env["LARPY_MODEL"], "model/quoted");
    assert_eq!(env["LARPY_BASE_URL"], "https://example.test/v1");
    assert_eq!(env["LARPY_SYSTEM_PROMPT"], "value=with=equals");

    let mut env = HashMap::new();
    env.insert("LARPY_API_KEY".to_string(), "".to_string());
    load_dotenv_into(&path, &mut env).unwrap();
    assert_eq!(env["LARPY_API_KEY"], "");

    let bad = temp.join("bad.env");
    std::fs::write(&bad, "# header\nNOT A PAIR secret-dotenv-value\n").unwrap();
    let error = load_dotenv_into(&bad, &mut HashMap::new()).unwrap_err();
    assert!(error.to_string().contains("line 2"));
    assert!(!error.to_string().contains("secret-dotenv-value"));

    let mut env = HashMap::new();
    load_dotenv_into(&temp.join("missing.env"), &mut env).unwrap();
    assert!(env.is_empty());
    assert!(matches!(
        load_dotenv_into(&temp, &mut HashMap::new()),
        Err(LarpyError::Config(_))
    ));
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn preferences_validate_and_import_legacy_desktop_json() {
    let defaults = AppPreferences::default();
    assert_eq!(defaults.theme, "midnight");
    assert_eq!(defaults.width, 420);
    assert_eq!(defaults.height, 640);
    assert!(defaults.compact);
    assert!(!defaults.voice_consent);

    let legacy = r#"{
        "width": 1200, "height": 800, "x": 10, "y": 20,
        "on_top": true, "theme": "phosphor", "compact": false,
        "voice_enabled": true, "voice_consent": true, "auto_speak": true,
        "tts_muted": false, "tts_rate": 9.5, "tts_voice": "  Ada  ",
        "stt_language": "fa-IR", "voice_input_engine": "local"
    }"#;
    let prefs = AppPreferences::from_json_str(legacy);
    assert_eq!(prefs.width, 1200);
    assert_eq!(prefs.theme, "phosphor");
    assert!(prefs.voice_consent);
    assert_eq!(prefs.tts_rate, 2.0);
    assert_eq!(prefs.tts_voice, "Ada");
    assert_eq!(prefs.stt_language, "fa-IR");
    assert_eq!(prefs.voice_input_engine, "local");
    assert!(prefs.auto_send_voice);
    assert!(!prefs.reduced_motion);

    let invalid = AppPreferences::from_json_str(
        r#"{"width": 10, "height": 99999, "theme": "neon", "tts_rate": "fast", "stt_language": "bad language!", "voice_input_engine": "bogus"}"#,
    );
    assert_eq!(invalid.width, 420);
    assert_eq!(invalid.height, 640);
    assert_eq!(invalid.theme, "midnight");
    assert_eq!(invalid.tts_rate, 1.0);
    assert_eq!(invalid.stt_language, "en-US");
    assert_eq!(invalid.voice_input_engine, "auto");
    assert_eq!(AppPreferences::from_json_str("not json").theme, "midnight");
}
