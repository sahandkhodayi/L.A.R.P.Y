"""Tests for desktop bridge, preferences, global hotkey parsing and assets."""

from __future__ import annotations

import json
import stat
import sys
from pathlib import Path
from typing import Any

import pytest

from larpy.errors import ConfigError, DesktopError, InvalidInputError
from larpy.ui.desktop.bridge import DesktopBridge
from larpy.ui.desktop.hotkey import (
    MOD_CONTROL,
    MOD_SHIFT,
    MOD_WIN,
    GlobalHotkey,
    parse_hotkey,
)
from larpy.ui.desktop.settings_store import (
    DEFAULT_HEIGHT,
    DEFAULT_WIDTH,
    DesktopSettings,
    DesktopSettingsStore,
)
from tests.test_desktop_runtime import RuntimeHarness


class FakeWindow:
    def __init__(self) -> None:
        self.on_top = False
        self.scripts: list[str] = []
        self.minimized = False
        self.destroyed = False

    def evaluate_js(self, script: str) -> None:
        self.scripts.append(script)

    def minimize(self) -> None:
        self.minimized = True

    def destroy(self) -> None:
        self.destroyed = True


class FailingWindow(FakeWindow):
    def evaluate_js(self, script: str) -> None:
        raise RuntimeError("window is closing")


def test_bridge_exposes_only_intended_public_methods() -> None:
    public_methods = {
        name
        for name in dir(DesktopBridge)
        if not name.startswith("_") and callable(getattr(DesktopBridge, name, None))
    }
    assert public_methods == {
        "bootstrap",
        "new_conversation",
        "load_conversation",
        "rename_conversation",
        "delete_conversation",
        "search_conversations",
        "test_connection",
        "list_models",
        "set_model",
        "send_message",
        "cancel_generation",
        "open_external",
        "reader_state",
        "reader_capture_page",
        "reader_capture_fullscreen",
        "reader_import_image_file",
        "reader_import_image_data_url",
        "reader_run_ocr",
        "reader_update_markdown",
        "reader_save_extraction",
        "reader_get_extraction",
        "reader_list_extractions",
        "reader_delete_extraction",
        "reader_send_extraction",
        "save_preferences",
        "window_minimize",
        "window_close",
        "window_toggle_on_top",
        "window_set_compact",
        "voice_status",
        "voice_transcribe",
    }
    assert not hasattr(DesktopBridge, "window")


def test_bridge_bootstrap_preferences_and_events(tmp_path: Path) -> None:
    harness = RuntimeHarness(tmp_path).start()
    try:
        store = DesktopSettingsStore(tmp_path / "desktop.json")
        bridge = DesktopBridge(harness.runtime, store)
        window = FakeWindow()
        bridge._attach_window(window)
        bridge._set_hotkey_status(True, None)

        data = bridge.bootstrap()
        assert data["ui"] == {
            "theme": "midnight",
            "always_on_top": False,
            "hotkey": "Ctrl+Shift+Space",
            "themes": ["midnight", "phosphor", "amber"],
            "hotkey_active": True,
            "hotkey_error": None,
            "compact": False,
            "voice_enabled": True,
            "voice_consent": False,
            "auto_speak": False,
            "tts_muted": False,
            "tts_rate": 1.0,
            "tts_voice": "",
            "stt_language": "en-US",
            "voice_input_engine": "auto",
        }
        assert "api_key" not in data["settings"]
        assert "api_key" not in json.dumps(data["ui"])

        bridge._push_event({"type": "text_delta", "text": 'héllo "world"'})
        assert len(window.scripts) == 1
        assert "window.LarpyDesktop" in window.scripts[0]
        assert '"type":"text_delta"' in window.scripts[0]
        assert "héllo" in window.scripts[0]

        bridge._push_event({"type": "text_delta", "text": "a\u2028b\u2029c"})
        assert len(window.scripts) == 2
        assert "\u2028" not in window.scripts[1]
        assert "\u2029" not in window.scripts[1]
        assert "\\u2028" in window.scripts[1]
        assert "\\u2029" in window.scripts[1]

        failing = FailingWindow()
        bridge._attach_window(failing)
        bridge._push_event({"type": "x"})  # must not raise
        bridge._set_hotkey_status(False, "conflict in use")
        assert bridge.bootstrap()["ui"]["hotkey_error"] == "conflict in use"
    finally:
        harness.close()


def test_bridge_preferences_roundtrip_and_validation(tmp_path: Path) -> None:
    harness = RuntimeHarness(tmp_path).start()
    try:
        store = DesktopSettingsStore(tmp_path / "desktop.json")
        bridge = DesktopBridge(harness.runtime, store)
        window = FakeWindow()
        bridge._attach_window(window)

        payload = bridge.save_preferences({"theme": "phosphor", "always_on_top": True})
        assert payload["theme"] == "phosphor"
        assert payload["always_on_top"] is True
        assert window.on_top is True
        assert store.load().theme == "phosphor"
        assert store.load().on_top is True

        toggled = bridge.window_toggle_on_top()
        assert toggled["always_on_top"] is False
        assert window.on_top is False
        assert store.load().on_top is False

        with pytest.raises(InvalidInputError):
            bridge.save_preferences({"theme": "neon"})
        with pytest.raises(InvalidInputError):
            bridge.save_preferences({"always_on_top": "yes"})
        with pytest.raises(InvalidInputError):
            bridge.save_preferences("nope")

        assert bridge.window_minimize() == {"ok": True}
        assert window.minimized is True
        assert bridge.window_close() == {"ok": True}
        assert window.destroyed is True

        unwindowed = DesktopBridge(harness.runtime, store)
        with pytest.raises(DesktopError):
            unwindowed.window_minimize()
        with pytest.raises(DesktopError):
            unwindowed.window_close()
    finally:
        harness.close()


def test_bridge_window_geometry_is_persisted(tmp_path: Path) -> None:
    harness = RuntimeHarness(tmp_path).start()
    try:
        store = DesktopSettingsStore(tmp_path / "desktop.json")
        bridge = DesktopBridge(harness.runtime, store)
        bridge._attach_window(FakeWindow())
        bridge.save_preferences({"theme": "amber", "always_on_top": True})
        bridge._save_window_geometry(840, 610, -120, 45)
        loaded = store.load()
        assert loaded.width == 840
        assert loaded.height == 610
        assert loaded.x == -120
        assert loaded.y == 45
        assert loaded.theme == "amber"
        assert loaded.on_top is True
    finally:
        harness.close()


def test_settings_store_defaults_for_missing_and_corrupt_files(tmp_path: Path) -> None:
    store = DesktopSettingsStore(tmp_path / "missing.json")
    assert store.load() == DesktopSettings()
    assert store.load().width == DEFAULT_WIDTH == 1080
    assert store.load().height == DEFAULT_HEIGHT == 720
    assert store.load().theme == "midnight"
    assert store.load().on_top is False

    for index, content in enumerate(
        [
            "not json",
            "[]",
            '"text"',
            "{} broken",
            "\udcff\udcfe".encode("utf-8", "replace").decode(),
        ]
    ):
        path = tmp_path / f"corrupt-{index}.json"
        path.write_text(content, encoding="utf-8", errors="replace")
        assert DesktopSettingsStore(path).load() == DesktopSettings()

    directory = tmp_path / "a-directory.json"
    directory.mkdir()
    assert DesktopSettingsStore(directory).load() == DesktopSettings()


def test_settings_store_roundtrip_validation_and_permissions(tmp_path: Path) -> None:
    path = tmp_path / "nested" / "desktop.json"
    store = DesktopSettingsStore(path)
    original = DesktopSettings(
        width=900,
        height=640,
        x=-300,
        y=42,
        on_top=True,
        theme="amber",
    )
    store.save(original)
    assert store.load() == original
    assert not path.with_suffix(".json.tmp").exists()
    if sys.platform != "win32":
        assert stat.S_IMODE(path.stat().st_mode) == 0o600

    path.write_text(
        json.dumps(
            {
                "width": 10,
                "height": 99999,
                "x": True,
                "y": "12",
                "on_top": 1,
                "theme": "neon",
            }
        ),
        encoding="utf-8",
    )
    loaded = store.load()
    assert loaded.width == DEFAULT_WIDTH
    assert loaded.height == DEFAULT_HEIGHT
    assert loaded.x is None
    assert loaded.y is None
    assert loaded.on_top is True
    assert loaded.theme == "midnight"

    partial = tmp_path / "partial.json"
    partial.write_text(json.dumps({"theme": "phosphor"}), encoding="utf-8")
    loaded_partial = DesktopSettingsStore(partial).load()
    assert loaded_partial.theme == "phosphor"
    assert loaded_partial.width == DEFAULT_WIDTH
    assert loaded_partial.height == DEFAULT_HEIGHT


def test_settings_store_save_failure_is_swallowed(tmp_path: Path) -> None:
    blocking_file = tmp_path / "blocking"
    blocking_file.write_text("file", encoding="utf-8")
    store = DesktopSettingsStore(blocking_file / "desktop.json")
    store.save(DesktopSettings(theme="phosphor"))  # must not raise


@pytest.mark.parametrize(
    ("value", "modifiers", "virtual_key", "label"),
    [
        ("Ctrl+Shift+Space", MOD_CONTROL | MOD_SHIFT, 0x20, "Ctrl+Shift+Space"),
        ("control+alt+k", MOD_CONTROL | 0x0001, ord("K"), "Control+Alt+K"),
        ("Win+1", MOD_WIN, ord("1"), "Win+1"),
        ("Ctrl+F12", MOD_CONTROL, 0x7B, "Ctrl+F12"),
        ("Alt+Tab", 0x0001, 0x09, "Alt+Tab"),
        ("Ctrl+Shift+Esc", MOD_CONTROL | MOD_SHIFT, 0x1B, "Ctrl+Shift+Esc"),
    ],
)
def test_parse_hotkey_valid(value: str, modifiers: int, virtual_key: int, label: str) -> None:
    spec = parse_hotkey(value)
    assert spec.modifiers == modifiers
    assert spec.virtual_key == virtual_key
    assert spec.label == label


@pytest.mark.parametrize(
    "value",
    [
        "",
        "Ctrl",
        "Shift+Space",
        "Ctrl+A+B",
        "Ctrl+F25",
        "Ctrl+F0",
        "Ctrl+Unknown",
        "Ctrl+",
        "+Space",
        "Ctrl++Space",
    ],
)
def test_parse_hotkey_invalid(value: str) -> None:
    with pytest.raises(ConfigError):
        parse_hotkey(value)


def test_global_hotkey_is_noop_off_windows() -> None:
    if sys.platform == "win32":
        pytest.skip("off-Windows behaviour only")
    calls: list[int] = []
    hotkey = GlobalHotkey("Ctrl+Shift+Space", lambda: calls.append(1))
    assert hotkey.supported is False
    assert hotkey.start() is False
    assert hotkey.active is False
    assert hotkey.error is not None
    assert "hotkeys" in hotkey.error
    assert "Ctrl+K" in hotkey.error
    hotkey.stop()
    assert calls == []


def test_run_desktop_wires_window_runtime_and_preferences(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import sys
    import types

    from larpy.config import Settings
    from larpy.ui.desktop import shell
    from larpy.ui.desktop.platform_support import DesktopEnvironment
    from larpy.ui.desktop.settings_store import DesktopSettingsStore

    db_path = tmp_path / "larpy.db"
    settings = Settings(api_key="test-secret-key", db_path=db_path)
    store = DesktopSettingsStore(tmp_path / "desktop.json")
    store.save(DesktopSettings(width=760, height=580, x=30, y=40, on_top=True, theme="amber"))

    class FakeEvent:
        def __init__(self) -> None:
            self.handlers: list[Any] = []

        def __iadd__(self, handler: Any) -> FakeEvent:
            self.handlers.append(handler)
            return self

        def fire(self) -> None:
            for handler in self.handlers:
                handler()

    class ShellWindow:
        def __init__(self) -> None:
            self.title = ""
            self.width = 760
            self.height = 580
            self.x = 30
            self.y = 40
            self.on_top = True
            self.minimized = False
            self.destroyed = False
            self.visible = True
            self.scripts: list[str] = []
            self.events = types.SimpleNamespace(
                resized=FakeEvent(),
                moved=FakeEvent(),
                closing=FakeEvent(),
                shown=FakeEvent(),
                minimized=FakeEvent(),
                restored=FakeEvent(),
            )

        def evaluate_js(self, script: str) -> None:
            self.scripts.append(script)

        def minimize(self) -> None:
            self.minimized = True

        def destroy(self) -> None:
            self.destroyed = True

        def hide(self) -> None:
            self.visible = False

        def show(self) -> None:
            self.visible = True

        def restore(self) -> None:
            self.minimized = False

    captured: dict[str, Any] = {}
    fake_window = ShellWindow()

    def fake_create_window(**kwargs: Any) -> ShellWindow:
        captured.update(kwargs)
        return fake_window

    def fake_start(**kwargs: Any) -> None:
        captured["start_kwargs"] = kwargs
        captured["bootstrap_during_run"] = captured["js_api"].bootstrap()
        fake_window.events.shown.fire()
        fake_window.width = 880
        fake_window.height = 620
        fake_window.x = 50
        fake_window.y = 60
        fake_window.events.resized.fire()
        fake_window.events.closing.fire()

    fake_webview = types.ModuleType("webview")
    fake_webview.create_window = fake_create_window  # type: ignore[attr-defined]
    fake_webview.start = fake_start  # type: ignore[attr-defined]
    fake_webview.active_window = lambda: None  # type: ignore[attr-defined]
    monkeypatch.setitem(sys.modules, "webview", fake_webview)
    fake_environment = DesktopEnvironment(
        platform="linux",
        is_wsl=True,
        wslg=True,
        display_server="wayland",
        backend="qt",
        backend_label="WSLg · Qt + QtWebEngine",
        available=True,
        reason=None,
        install_hint="pip install -e '.[linux-desktop]'",
        global_hotkey_supported=False,
        global_hotkey_reason="Global hotkeys are unavailable on Wayland/WSLg.",
        notes=("WSLg note",),
    )

    assert shell.run_desktop(settings, environment=fake_environment) == 0
    assert captured["width"] == 760
    assert captured["height"] == 580
    assert captured["min_size"] == (380, 460)
    assert captured["resizable"] is True
    assert captured["text_select"] is True
    assert captured["on_top"] is True
    assert captured["url"] == str(shell._INDEX_FILE)
    assert captured["start_kwargs"]["gui"] == "qt"
    assert captured["start_kwargs"]["private_mode"] is True
    if "icon" in captured["start_kwargs"]:
        assert Path(captured["start_kwargs"]["icon"]).is_file()
    assert captured["js_api"].__class__.__name__ == "DesktopBridge"
    assert captured["bootstrap_during_run"]["ui"]["theme"] == "amber"
    assert captured["bootstrap_during_run"]["ui"]["hotkey_active"] is False
    assert captured["bootstrap_during_run"]["platform"]["desktop_backend"] == (
        "WSLg · Qt + QtWebEngine"
    )
    assert "api_key" not in captured["bootstrap_during_run"]["settings"]
    # The backend is shut down after the GUI loop exits.
    with pytest.raises(DesktopError):
        captured["js_api"].bootstrap()
    loaded = store.load()
    assert (loaded.width, loaded.height, loaded.x, loaded.y) == (880, 620, 50, 60)
    assert loaded.theme == "amber"
    assert loaded.on_top is True


def test_desktop_assets_are_local_and_referenced_files_exist() -> None:
    assets = Path(__file__).resolve().parents[1] / "src" / "larpy" / "ui" / "desktop" / "assets"
    required = [
        "index.html",
        "styles.css",
        "app.js",
        "markdown.js",
        "icons.js",
        "vendor/markdown-it/markdown-it.min.js",
        "vendor/markdown-it/LICENSE",
        "vendor/highlight/highlight.min.js",
        "vendor/highlight/github-dark.min.css",
        "vendor/highlight/LICENSE",
        "vendor/katex/katex.min.js",
        "vendor/katex/katex.min.css",
        "vendor/katex/LICENSE",
    ]
    for relative in required:
        path = assets / relative
        assert path.is_file(), relative
        assert path.stat().st_size > 0, relative
    assert len(list((assets / "vendor" / "katex" / "fonts").glob("*.woff2"))) >= 18

    html = (assets / "index.html").read_text(encoding="utf-8")
    assert "Content-Security-Policy" in html
    assert "default-src 'self'" in html
    assert "script-src 'self'" in html
    assert 'id="btn-capture"' in html
    assert 'id="btn-think"' in html and "disabled" in html
    assert 'id="btn-stop"' in html
    assert 'id="conversation-list"' in html
    assert 'id="settings-modal"' in html
    assert 'id="reader-modal"' in html
    assert 'id="reader-markdown"' in html
    assert 'id="reader-mode"' in html

    import re

    for _attribute, value in re.findall(r'(src|href)="([^"]+)"', html):
        if value.startswith("#"):
            continue
        assert not value.startswith(("http://", "https://", "//")), value
        assert (assets / value).is_file(), f"missing referenced asset: {value}"

    for name in ("index.html", "styles.css", "app.js", "markdown.js"):
        text = (assets / name).read_text(encoding="utf-8")
        assert "http://" not in text
        assert "https://" not in text

    app_js = (assets / "app.js").read_text(encoding="utf-8")
    for method in (
        "bootstrap",
        "new_conversation",
        "load_conversation",
        "rename_conversation",
        "delete_conversation",
        "search_conversations",
        "test_connection",
        "list_models",
        "set_model",
        "send_message",
        "cancel_generation",
        "save_preferences",
        "window_toggle_on_top",
        "reader_state",
        "reader_capture_page",
        "reader_run_ocr",
        "reader_save_extraction",
        "reader_send_extraction",
    ):
        assert f'"{method}"' in app_js

    markdown_js = (assets / "markdown.js").read_text(encoding="utf-8")
    assert "renderMarkdown" in markdown_js
    assert "katex.renderToString" in markdown_js
    assert "hljs.highlight" in markdown_js
    assert "html: false" in markdown_js
