"""Tests for the native Qt companion startup and local credential setup."""

from __future__ import annotations

import os
from pathlib import Path

from larpy.ui.qt import app as qt_app


def test_api_key_is_saved_without_exposing_or_overwriting_other_settings(
    tmp_path: Path, monkeypatch
) -> None:
    config = tmp_path / ".larpy" / ".env"
    config.parent.mkdir(parents=True)
    config.write_text("LARPY_MODEL=custom/model\nOTHER_SETTING=keep-me\n", encoding="utf-8")
    monkeypatch.setattr(qt_app, "_user_env_path", lambda: config)

    saved = qt_app._write_user_api_key("tokenrouter-test-key")

    assert saved == config
    lines = config.read_text(encoding="utf-8").splitlines()
    assert "LARPY_API_KEY=tokenrouter-test-key" in lines
    assert "LARPY_MODEL=custom/model" in lines
    assert "OTHER_SETTING=keep-me" in lines
    assert sum(line.startswith("LARPY_API_KEY=") for line in lines) == 1
    assert "tokenrouter-test-key" not in repr(qt_app.Settings)


def test_api_key_writer_rejects_empty_or_whitespace_values(
    tmp_path: Path, monkeypatch
) -> None:
    config = tmp_path / ".larpy" / ".env"
    monkeypatch.setattr(qt_app, "_user_env_path", lambda: config)

    for candidate in ("", "has spaces", "contains\nnewline"):
        try:
            qt_app._write_user_api_key(candidate)
        except ValueError:
            pass
        else:
            raise AssertionError("Invalid API key input should be rejected.")
    assert not config.exists()


def test_runtime_factory_uses_the_configured_tokenrouter_settings(tmp_path: Path) -> None:
    settings = qt_app.Settings(
        api_key="unit-test-token",
        db_path=tmp_path / "larpy.db",
    )

    runtime = qt_app._build_runtime(settings)
    assert runtime.info.base_url == "https://api.tokenrouter.com/v1"
    assert runtime.info.model == "deepseek/deepseek-v4.1-flash-1214-free"
    assert runtime.info.credentials_configured is True
    runtime.shutdown()
