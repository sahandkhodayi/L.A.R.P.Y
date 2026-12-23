"""Static safety and honesty checks for the GitHub Pages web client."""

from __future__ import annotations

from pathlib import Path

INDEX = (Path(__file__).resolve().parents[1] / "index.html").read_text(encoding="utf-8")


def function_body(name: str, next_name: str) -> str:
    start = INDEX.index(name)
    end = INDEX.index(next_name, start)
    return INDEX[start:end]


def test_web_key_is_session_only_and_never_persisted() -> None:
    assert "sessionStorage.setItem(KEY_STORE" in INDEX
    assert "sessionStorage.getItem(KEY_STORE)" in INDEX
    clean = function_body("function save()", "function apiKey()")
    assert "localStorage.setItem(STORE, JSON.stringify(clean))" in clean
    assert "key" not in clean
    assert "?key=" not in INDEX
    assert "X-API-Key" in INDEX


def test_web_connection_status_requires_real_completion_and_redacts_errors() -> None:
    assert "fetchWithTimeout(`${base}/api/test`" in INDEX
    discover = function_body("async function discoverModels()", "function saveSettings()")
    assert 'setConnection("ok"' not in discover
    assert 'setConnection("idle", "Models loaded"' in discover
    assert "function redactText(text, extraKey" in INDEX
    assert "partial · not saved" in INDEX
    assert "Could not discover models" in INDEX
    test_connection = function_body(
        "async function testConnection()", "async function discoverModels()"
    )
    assert "key !== apiKey()" in test_connection
    assert "redactText(String(data.reply" in test_connection
    assert "TimeoutError" in INDEX
    save_settings = function_body("function saveSettings()", "function clearSavedKey()")
    assert "key !== apiKey()" in save_settings
    assert '$("chatWrap").addEventListener("scroll"' not in INDEX


def test_web_reader_scope_and_defaults_are_documented_honestly() -> None:
    assert "Reader runs locally in the L.A.R.P.Y. desktop app" in INDEX
    assert "This hosted web page cannot run the local Python OCR engine" in INDEX
    assert "https://larpy-api.onrender.com" in INDEX
    assert "deepseek/deepseek-v4.1-flash-1214-free" in INDEX
    assert "api.tokenrouter.io" not in INDEX
    assert "connect-src https: http://localhost:* http://127.0.0.1:*" in INDEX
