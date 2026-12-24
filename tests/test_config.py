"""Tests for environment-based configuration."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

from larpy.config import (
    DEFAULT_BASE_URL,
    DEFAULT_HOTKEY,
    DEFAULT_MODEL,
    DEFAULT_REQUEST_TIMEOUT,
    DEFAULT_SYSTEM_PROMPT,
    Settings,
    load_env_file,
)
from larpy.errors import ConfigError


def make_env(**overrides: str) -> dict[str, str]:
    env = {"LARPY_API_KEY": "test-key-value"}
    env.update(overrides)
    return env


def test_defaults_from_env() -> None:
    settings = Settings.from_env(make_env())

    assert settings.provider == "openai_compatible"
    assert settings.base_url == DEFAULT_BASE_URL == "https://api.tokenrouter.com/v1"
    assert settings.model == DEFAULT_MODEL == "deepseek/deepseek-v4.1-flash-1214-free"
    assert settings.api_key == "test-key-value"
    assert settings.request_timeout == DEFAULT_REQUEST_TIMEOUT == 60.0
    assert settings.db_path == Path.home() / ".larpy" / "larpy.db"
    assert settings.system_prompt == DEFAULT_SYSTEM_PROMPT.strip()
    assert "L.A.R.P.Y." in settings.system_prompt
    assert settings.hotkey == DEFAULT_HOTKEY == "Ctrl+Shift+Space"
    assert settings.vision_provider is None
    assert settings.vision_model is None


def test_custom_values_and_normalization() -> None:
    settings = Settings.from_env(
        make_env(
            LARPY_API_KEY="  test-key-value  ",
            LARPY_PROVIDER=" OpenAI_Compatible ",
            LARPY_BASE_URL=" https://example.test/api/v1/ ",
            LARPY_MODEL="  provider/model-x  ",
            LARPY_DB_PATH="~/custom/larpy.db",
            LARPY_REQUEST_TIMEOUT=" 12.5 ",
            LARPY_SYSTEM_PROMPT="  Be terse.  ",
            LARPY_HOTKEY="  Ctrl+Alt+L  ",
        )
    )

    assert settings.provider == "openai_compatible"
    assert settings.base_url == "https://example.test/api/v1"
    assert settings.model == "provider/model-x"
    assert settings.api_key == "test-key-value"
    assert settings.db_path == Path.home() / "custom" / "larpy.db"
    assert settings.request_timeout == 12.5
    assert settings.system_prompt == "Be terse."
    assert settings.hotkey == "Ctrl+Alt+L"


def test_empty_system_prompt_disables_it() -> None:
    settings = Settings.from_env(make_env(LARPY_SYSTEM_PROMPT=""))
    assert settings.system_prompt == ""


def test_optional_vision_configuration_is_validated_but_disabled_by_default() -> None:
    settings = Settings.from_env(
        make_env(
            LARPY_VISION_PROVIDER=" OpenAI_Compatible ",
            LARPY_VISION_MODEL=" provider/vision-model ",
        )
    )
    assert settings.vision_provider == "openai_compatible"
    assert settings.vision_model == "provider/vision-model"

    empty = Settings.from_env(make_env(LARPY_VISION_PROVIDER="", LARPY_VISION_MODEL=""))
    assert empty.vision_provider is None and empty.vision_model is None

    with pytest.raises(ConfigError, match="Set both LARPY_VISION_PROVIDER"):
        Settings.from_env(make_env(LARPY_VISION_PROVIDER="openai_compatible"))
    with pytest.raises(ConfigError, match="Set both LARPY_VISION_PROVIDER"):
        Settings.from_env(make_env(LARPY_VISION_MODEL="provider/vision-model"))
    with pytest.raises(ConfigError, match="Unsupported LARPY_VISION_PROVIDER"):
        Settings.from_env(
            make_env(LARPY_VISION_PROVIDER="bogus", LARPY_VISION_MODEL="provider/vision-model")
        )
    with pytest.raises(ConfigError, match="LARPY_MODEL must not contain whitespace"):
        Settings.from_env(
            make_env(LARPY_VISION_PROVIDER="openai_compatible", LARPY_VISION_MODEL="bad model")
        )


@pytest.mark.parametrize(
    ("raw_url", "expected"),
    [
        ("http://localhost:11434/v1/", "http://localhost:11434/v1"),
        ("http://LOCALHOST:1234/v1", "http://LOCALHOST:1234/v1"),
        ("http://127.0.0.1:8080/v1", "http://127.0.0.1:8080/v1"),
        ("http://127.0.0.2/v1", "http://127.0.0.2/v1"),
        ("http://127.1.2.3/v1", "http://127.1.2.3/v1"),
        ("http://[::1]:11434/v1/", "http://[::1]:11434/v1"),
        ("http://[0:0:0:0:0:0:0:1]/v1", "http://[0:0:0:0:0:0:0:1]/v1"),
    ],
)
def test_http_loopback_base_urls_are_allowed(raw_url: str, expected: str) -> None:
    settings = Settings.from_env(make_env(LARPY_BASE_URL=raw_url))
    assert settings.base_url == expected


@pytest.mark.parametrize(
    "url",
    [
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
    ],
)
def test_plain_http_remote_base_urls_are_rejected(url: str) -> None:
    with pytest.raises(ConfigError) as excinfo:
        Settings.from_env(make_env(LARPY_BASE_URL=url))
    message = str(excinfo.value)
    assert "LARPY_BASE_URL" in message
    assert "https://" in message


@pytest.mark.parametrize(
    "url",
    [
        "https://api.tokenrouter.com/v1",
        "https://example.test:8443/v1",
        "https://[2001:db8::1]/v1",
        "https://localhost:8443/v1",
        "https://127.0.0.1:8443/v1",
    ],
)
def test_https_base_urls_are_allowed_for_any_valid_host(url: str) -> None:
    settings = Settings.from_env(make_env(LARPY_BASE_URL=url))
    assert settings.base_url == url


def test_from_env_reads_process_environment(monkeypatch: pytest.MonkeyPatch) -> None:
    for name in (
        "LARPY_PROVIDER",
        "LARPY_BASE_URL",
        "LARPY_MODEL",
        "LARPY_DB_PATH",
        "LARPY_REQUEST_TIMEOUT",
        "LARPY_SYSTEM_PROMPT",
        "LARPY_HOTKEY",
    ):
        monkeypatch.delenv(name, raising=False)
    monkeypatch.setenv("LARPY_API_KEY", "env-key")

    settings = Settings.from_env()

    assert settings.api_key == "env-key"
    assert settings.model == DEFAULT_MODEL


@pytest.mark.parametrize(
    ("overrides", "expected"),
    [
        ({"LARPY_API_KEY": ""}, "LARPY_API_KEY"),
        ({"LARPY_API_KEY": "   "}, "LARPY_API_KEY"),
        ({"LARPY_API_KEY": "key with space"}, "LARPY_API_KEY"),
        ({"LARPY_API_KEY": "key\ninjected"}, "LARPY_API_KEY"),
        ({"LARPY_API_KEY": "k" * 5000}, "LARPY_API_KEY"),
        ({"LARPY_PROVIDER": "bogus"}, "LARPY_PROVIDER"),
        ({"LARPY_BASE_URL": "ftp://example.test/v1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "not-a-url"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://user:pass@example.test/v1"}, "credentials"),
        ({"LARPY_BASE_URL": "https://example.test/v1?x=1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://example.test/v1#frag"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://example.test/v1?"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://example.test/v1#"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://example.test:0/v1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://example.test:/v1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://example.test:65536/v1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "http://localhost:0/v1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "http://[::1]:/v1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "http://localhost%2f.evil.test/v1"}, "https://"),
        ({"LARPY_BASE_URL": "https://example.test/v 1"}, "LARPY_BASE_URL"),
        ({"LARPY_BASE_URL": "https://example.test:abc/v1"}, "LARPY_BASE_URL"),
        ({"LARPY_MODEL": ""}, "LARPY_MODEL"),
        ({"LARPY_MODEL": "  "}, "LARPY_MODEL"),
        ({"LARPY_MODEL": "model with space"}, "LARPY_MODEL"),
        ({"LARPY_MODEL": "model\nname"}, "LARPY_MODEL"),
        ({"LARPY_MODEL": "m" * 201}, "LARPY_MODEL"),
        ({"LARPY_REQUEST_TIMEOUT": "abc"}, "LARPY_REQUEST_TIMEOUT"),
        ({"LARPY_REQUEST_TIMEOUT": "0"}, "LARPY_REQUEST_TIMEOUT"),
        ({"LARPY_REQUEST_TIMEOUT": "-5"}, "LARPY_REQUEST_TIMEOUT"),
        ({"LARPY_REQUEST_TIMEOUT": "nan"}, "LARPY_REQUEST_TIMEOUT"),
        ({"LARPY_REQUEST_TIMEOUT": "inf"}, "LARPY_REQUEST_TIMEOUT"),
        ({"LARPY_REQUEST_TIMEOUT": "601"}, "LARPY_REQUEST_TIMEOUT"),
        ({"LARPY_REQUEST_TIMEOUT": ""}, "LARPY_REQUEST_TIMEOUT"),
        ({"LARPY_HOTKEY": ""}, "LARPY_HOTKEY"),
        ({"LARPY_HOTKEY": "   "}, "LARPY_HOTKEY"),
        ({"LARPY_HOTKEY": "Ctrl+\nA"}, "LARPY_HOTKEY"),
        ({"LARPY_HOTKEY": "k" * 65}, "LARPY_HOTKEY"),
    ],
)
def test_invalid_configuration_raises_config_error(
    overrides: dict[str, str], expected: str
) -> None:
    env = make_env(**overrides)
    with pytest.raises(ConfigError) as excinfo:
        Settings.from_env(env)
    assert expected in str(excinfo.value)


def test_missing_api_key_raises_config_error() -> None:
    with pytest.raises(ConfigError) as excinfo:
        Settings.from_env({})
    assert "LARPY_API_KEY" in str(excinfo.value)
    assert ".env.example" in str(excinfo.value)


def test_missing_api_key_message_never_contains_other_secret_values() -> None:
    with pytest.raises(ConfigError) as excinfo:
        Settings.from_env({"LARPY_API_KEY": "super-secret-key\nbad"})
    assert "super-secret-key" not in str(excinfo.value)


def test_repr_hides_api_key() -> None:
    settings = Settings.from_env(make_env(LARPY_API_KEY="very-secret-api-key"))
    rendered = repr(settings)
    assert "very-secret-api-key" not in rendered
    assert "api_key" not in rendered
    assert "deepseek/deepseek-v4.1-flash-1214-free" in rendered


def test_direct_construction_validates_and_normalizes() -> None:
    settings = Settings(api_key=" key ", base_url="https://example.test/v1/", model=" m1 ")
    assert settings.api_key == "key"
    assert settings.base_url == "https://example.test/v1"
    assert settings.model == "m1"

    with pytest.raises(ConfigError):
        Settings(api_key="key", request_timeout=0)
    with pytest.raises(ConfigError):
        Settings(api_key="key", request_timeout=float("inf"))
    with pytest.raises(ConfigError):
        Settings(api_key="key", base_url="http://example.test/v1")


def test_direct_construction_rejects_bool_timeout() -> None:
    with pytest.raises(ConfigError):
        Settings(api_key="key", request_timeout=True)  # type: ignore[arg-type]


def test_empty_db_path_uses_default() -> None:
    settings = Settings.from_env(make_env(LARPY_DB_PATH="   "))
    assert settings.db_path == Path.home() / ".larpy" / "larpy.db"


def test_relative_db_path_is_preserved() -> None:
    settings = Settings.from_env(make_env(LARPY_DB_PATH="data/local.db"))
    assert settings.db_path == Path("data/local.db")


def test_load_env_file_missing_file_is_noop(tmp_path: Path) -> None:
    env: dict[str, str] = {}
    load_env_file(tmp_path / "missing.env", env)
    assert env == {}


def test_load_env_file_parses_and_does_not_override(tmp_path: Path) -> None:
    env_file = tmp_path / ".env"
    env_file.write_text(
        "\ufeff# comment\n"
        "\n"
        "LARPY_API_KEY=from-file\n"
        "export LARPY_MODEL='model/quoted'\n"
        'LARPY_BASE_URL="https://example.test/v1"\n'
        "LARPY_SYSTEM_PROMPT=value=with=equals\n",
        encoding="utf-8",
    )
    env: dict[str, str] = {"LARPY_API_KEY": "already-set"}

    load_env_file(env_file, env)

    assert env["LARPY_API_KEY"] == "already-set"
    assert env["LARPY_MODEL"] == "model/quoted"
    assert env["LARPY_BASE_URL"] == "https://example.test/v1"
    assert env["LARPY_SYSTEM_PROMPT"] == "value=with=equals"


def test_load_env_file_existing_empty_value_is_not_overridden(tmp_path: Path) -> None:
    env_file = tmp_path / ".env"
    env_file.write_text("LARPY_API_KEY=from-file\n", encoding="utf-8")
    env = {"LARPY_API_KEY": ""}
    load_env_file(env_file, env)
    assert env["LARPY_API_KEY"] == ""


@pytest.mark.parametrize(
    "line",
    [
        "NOT_A_PAIR",
        "1INVALID_KEY=value",
        "BAD-KEY=value",
        "=value",
    ],
)
def test_load_env_file_rejects_malformed_lines_without_leaking_values(
    tmp_path: Path, line: str
) -> None:
    env_file = tmp_path / ".env"
    env_file.write_text(f"# header\n{line}\n", encoding="utf-8")
    with pytest.raises(ConfigError) as excinfo:
        load_env_file(env_file, {})
    message = str(excinfo.value)
    assert "line 2" in message
    if "=" in line:
        assert line.split("=", 1)[1] or "value" not in message


def test_load_env_file_rejects_directory(tmp_path: Path) -> None:
    with pytest.raises(ConfigError):
        load_env_file(tmp_path, {})


def test_load_env_file_populates_os_environ(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    env_file = tmp_path / ".env"
    env_file.write_text("LARPY_API_KEY=from-dotenv\n", encoding="utf-8")
    monkeypatch.delenv("LARPY_API_KEY", raising=False)

    load_env_file(env_file)

    import os

    assert os.environ["LARPY_API_KEY"] == "from-dotenv"


def test_settings_can_be_built_from_loaded_env_file(tmp_path: Path) -> None:
    env_file = tmp_path / ".env"
    env_file.write_text("LARPY_API_KEY=file-key\nLARPY_MODEL=file-model\n", encoding="utf-8")
    env: dict[str, Any] = {}
    load_env_file(env_file, env)
    settings = Settings.from_env(env)
    assert settings.api_key == "file-key"
    assert settings.model == "file-model"
