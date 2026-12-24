"""Native desktop shell built with pywebview + local HTML assets."""

from __future__ import annotations

import contextlib
import sys
import threading
from collections.abc import Callable
from pathlib import Path
from typing import Any

from larpy import __version__
from larpy.capture import CaptureStore, create_capture_manager
from larpy.config import Settings
from larpy.conversation.service import ConversationService
from larpy.errors import ConfigError, DesktopError
from larpy.extraction.ocr import OcrService, create_ocr_service
from larpy.providers import create_provider
from larpy.reader import ReaderService
from larpy.speech import create_speech_transcriber
from larpy.storage.sqlite import SQLiteConversationStore
from larpy.ui.desktop.bridge import DesktopBridge
from larpy.ui.desktop.controller import DesktopRuntime, RuntimeInfo
from larpy.ui.desktop.hotkey import GlobalHotkey, parse_hotkey
from larpy.ui.desktop.platform_support import (
    DesktopEnvironment,
    probe_desktop_environment,
)
from larpy.ui.desktop.settings_store import (
    COMPACT_HEIGHT,
    COMPACT_WIDTH,
    MAX_HEIGHT,
    MAX_WIDTH,
    MIN_HEIGHT,
    MIN_WIDTH,
    DesktopSettingsStore,
)

ASSETS_DIR = Path(__file__).resolve().parent / "assets"
_INDEX_FILE = ASSETS_DIR / "index.html"
_ICON_FILE = ASSETS_DIR / "app-icon.png"
_ICON_ICO_FILE = ASSETS_DIR / "app-icon.ico"


def _build_runtime(settings: Settings) -> DesktopRuntime:
    info = RuntimeInfo(
        provider=settings.provider,
        base_url=settings.base_url,
        model=settings.model,
        request_timeout=settings.request_timeout,
        db_path=str(settings.db_path),
        hotkey=settings.hotkey,
        system_prompt_enabled=bool(settings.system_prompt),
        app_version=__version__,
        credentials_configured=bool(settings.api_key),
    )
    capture_store = CaptureStore(settings.db_path.expanduser().parent / "captures")
    capture_manager = create_capture_manager(capture_store)
    ocr_service: OcrService = create_ocr_service()

    def service_factory() -> tuple[ConversationService, Callable[[], None]]:
        store = SQLiteConversationStore(settings.db_path)
        try:
            provider = create_provider(settings)
        except Exception:
            store.close()
            raise
        service = ConversationService(
            store=store,
            provider=provider,
            model=settings.model,
            system_prompt=settings.system_prompt,
        )
        return service, store.close

    def reader_factory(service: ConversationService) -> ReaderService:
        return ReaderService(
            store=service.store,
            capture_manager=capture_manager,
            ocr_service=ocr_service,
        )

    return DesktopRuntime(
        service_factory=service_factory,
        info=info,
        reader_factory=reader_factory,
        transcriber=create_speech_transcriber(),
    )


def _apply_dark_titlebar() -> None:
    """Apply Windows dark title bar and the custom application icon when possible."""
    if sys.platform != "win32":
        return
    try:
        import ctypes
        from ctypes import wintypes

        import webview

        active = webview.active_window()
        if active is None or active.native is None:
            return
        handle = getattr(active.native, "Handle", None)
        if handle is None:
            return
        hwnd = int(handle.ToInt64()) if hasattr(handle, "ToInt64") else int(handle)
        value = ctypes.c_int(1)
        dwmapi = ctypes.windll.dwmapi
        dwmapi.DwmSetWindowAttribute(
            wintypes.HWND(hwnd),
            wintypes.DWORD(20),  # DWMWA_USE_IMMERSIVE_DARK_MODE
            ctypes.byref(value),
            ctypes.sizeof(value),
        )
        if _ICON_ICO_FILE.is_file():
            user32 = ctypes.windll.user32
            image_icon = 1
            lr_loadfromfile = 0x0010
            wm_seticon = 0x0080
            icon_handle = user32.LoadImageW(
                None,
                str(_ICON_ICO_FILE),
                image_icon,
                0,
                0,
                lr_loadfromfile,
            )
            if icon_handle:
                user32.SendMessageW(hwnd, wm_seticon, 0, icon_handle)
                user32.SendMessageW(hwnd, wm_seticon, 1, icon_handle)
    except Exception:
        pass


def _window_geometry(window: Any) -> tuple[int, int, int, int] | None:
    try:
        width = int(window.width)
        height = int(window.height)
        x = int(window.x)
        y = int(window.y)
    except Exception:
        return None
    if width < MIN_WIDTH or height < MIN_HEIGHT:
        return None
    width = min(width, MAX_WIDTH)
    height = min(height, MAX_HEIGHT)
    return width, height, x, y


def run_desktop(settings: Settings, *, environment: DesktopEnvironment | None = None) -> int:
    """Launch the desktop UI. Returns a process exit code."""
    if not _INDEX_FILE.is_file():
        raise ConfigError(f"Desktop assets are missing: {_INDEX_FILE}")
    env = probe_desktop_environment() if environment is None else environment
    if not env.available:
        reason = env.reason or "No supported desktop backend is available."
        raise DesktopError(f"{reason} {env.install_hint}")
    parse_hotkey(settings.hotkey)
    try:
        import webview
    except ImportError as exc:
        raise ConfigError(
            "The desktop UI requires pywebview. Install it with `pip install -e .`, "
            "or use `larpy --tui`."
        ) from exc

    settings_store = DesktopSettingsStore(settings.db_path.expanduser().parent / "desktop.json")
    preferences = settings_store.load()
    runtime = _build_runtime(settings)
    runtime.start()
    bridge = DesktopBridge(runtime, settings_store, environment=env)
    hotkey: GlobalHotkey | None = None
    save_timer: threading.Timer | None = None
    timer_lock = threading.Lock()
    visible = True
    visible_lock = threading.Lock()
    minimized = False
    window: Any = None

    def schedule_geometry_save() -> None:
        nonlocal save_timer
        if window is None:
            return

        def save() -> None:
            geometry = _window_geometry(window)
            if geometry is not None:
                bridge._save_window_geometry(*geometry)

        with timer_lock:
            if save_timer is not None:
                save_timer.cancel()
            save_timer = threading.Timer(0.4, save)
            save_timer.daemon = True
            save_timer.start()

    def save_geometry_now() -> None:
        geometry = _window_geometry(window)
        if geometry is not None:
            bridge._save_window_geometry(*geometry)

    def toggle_visibility() -> None:
        nonlocal visible
        if window is None:
            return
        with visible_lock:
            try:
                if visible:
                    window.hide()
                    visible = False
                else:
                    window.show()
                    if minimized:
                        window.restore()
                    visible = True
            except Exception:
                pass

    def on_minimized() -> None:
        nonlocal minimized
        minimized = True

    def on_restored() -> None:
        nonlocal minimized
        minimized = False

    try:
        initial_width = COMPACT_WIDTH if preferences.compact else preferences.width
        initial_height = COMPACT_HEIGHT if preferences.compact else preferences.height
        window = webview.create_window(
            title="L.A.R.P.Y. — Personal AI Companion",
            url=str(_INDEX_FILE),
            js_api=bridge,
            width=initial_width,
            height=initial_height,
            x=preferences.x,
            y=preferences.y,
            min_size=(MIN_WIDTH, MIN_HEIGHT),
            resizable=True,
            background_color="#070b0f",
            text_select=True,
            zoomable=False,
            on_top=preferences.on_top,
            confirm_close=False,
            easy_drag=False,
        )
        if window is None:
            raise DesktopError("The desktop window could not be created.")
        bridge._attach_window(window)
        window.events.resized += schedule_geometry_save
        window.events.moved += schedule_geometry_save

        def on_closing() -> None:
            if save_timer is not None:
                save_timer.cancel()
            save_geometry_now()

        window.events.closing += on_closing
        window.events.shown += _apply_dark_titlebar
        window.events.minimized += on_minimized
        window.events.restored += on_restored

        hotkey = GlobalHotkey(settings.hotkey, toggle_visibility)
        hotkey_ok = hotkey.start()
        bridge._set_hotkey_status(hotkey_ok, hotkey.error)
        if not hotkey_ok and hotkey.error and sys.platform == "win32":
            print(f"L.A.R.P.Y. hotkey warning: {hotkey.error}", file=sys.stderr)

        start_kwargs: dict[str, Any] = {"gui": env.pywebview_gui, "private_mode": True}
        if _ICON_FILE.is_file():
            start_kwargs["icon"] = str(_ICON_FILE)
        try:
            webview.start(**start_kwargs)
        except Exception as exc:
            raise DesktopError(
                f"Could not start the desktop window: {exc}. "
                "On WSL/Linux install a pywebview GUI backend or run `larpy --tui`."
            ) from exc
    finally:
        with contextlib.suppress(Exception):
            if save_timer is not None:
                save_timer.cancel()
        if hotkey is not None:
            hotkey.stop()
        runtime.shutdown()
    return 0
