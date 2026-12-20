"""Global show/hide hotkey support (Windows RegisterHotKey; no fake Linux support)."""

from __future__ import annotations

import contextlib
import ctypes
import os
import sys
import threading
from collections.abc import Callable
from dataclasses import dataclass

from larpy.errors import ConfigError


def _unsupported_reason() -> str:
    if sys.platform.startswith("linux"):
        if os.environ.get("WAYLAND_DISPLAY"):
            return (
                "Global hotkeys are not supported on Wayland/WSLg. Use in-app shortcuts "
                "(Ctrl+K, Ctrl+Shift+S) while the window is focused."
            )
        return (
            "Global hotkeys are not implemented for Linux/X11 in this build. Use in-app "
            "shortcuts (Ctrl+K, Ctrl+Shift+S) while the window is focused."
        )
    if sys.platform == "darwin":
        return (
            "Global hotkeys are not supported on macOS in this build. Use in-app shortcuts "
            "(Ctrl+K, Ctrl+Shift+S) while the window is focused."
        )
    return "Global hotkeys are only supported on Windows."


MOD_ALT = 0x0001
MOD_CONTROL = 0x0002
MOD_SHIFT = 0x0004
MOD_WIN = 0x0008
MOD_NOREPEAT = 0x4000

_MODIFIER_ALIASES: dict[str, int] = {
    "ctrl": MOD_CONTROL,
    "control": MOD_CONTROL,
    "alt": MOD_ALT,
    "shift": MOD_SHIFT,
    "win": MOD_WIN,
    "windows": MOD_WIN,
    "super": MOD_WIN,
}

_KEY_ALIASES: dict[str, int] = {
    "space": 0x20,
    "enter": 0x0D,
    "return": 0x0D,
    "tab": 0x09,
    "escape": 0x1B,
    "esc": 0x1B,
    "backspace": 0x08,
    "delete": 0x2E,
    "insert": 0x2D,
    "home": 0x24,
    "end": 0x23,
    "pageup": 0x21,
    "pagedown": 0x22,
    "up": 0x26,
    "down": 0x28,
    "left": 0x25,
    "right": 0x27,
}


@dataclass(frozen=True, slots=True)
class HotkeySpec:
    """Parsed Win32 hotkey specification."""

    modifiers: int
    virtual_key: int
    label: str


def parse_hotkey(value: str) -> HotkeySpec:
    """Parse strings such as ``Ctrl+Shift+Space`` into Win32 modifiers/key codes."""
    parts = [part.strip() for part in value.split("+")]
    if not parts or any(not part for part in parts):
        raise ConfigError(f"Invalid LARPY_HOTKEY {value!r}. Example: Ctrl+Shift+Space.")
    modifiers = 0
    key: int | None = None
    labels: list[str] = []
    for index, part in enumerate(parts):
        lowered = part.lower()
        if lowered in _MODIFIER_ALIASES:
            if index == len(parts) - 1:
                raise ConfigError(
                    f"Invalid LARPY_HOTKEY {value!r}: the last part must be a key, not a modifier."
                )
            modifiers |= _MODIFIER_ALIASES[lowered]
            labels.append(lowered.capitalize())
            continue
        if key is not None:
            raise ConfigError(
                f"Invalid LARPY_HOTKEY {value!r}: only one non-modifier key is allowed."
            )
        if lowered in _KEY_ALIASES:
            key = _KEY_ALIASES[lowered]
            labels.append(lowered.capitalize())
        elif len(part) == 1 and part.isalpha():
            key = ord(part.upper())
            labels.append(part.upper())
        elif len(part) == 1 and part.isdigit():
            key = ord(part)
            labels.append(part)
        elif lowered.startswith("f") and lowered[1:].isdigit():
            number = int(lowered[1:])
            if not 1 <= number <= 24:
                raise ConfigError(f"Invalid LARPY_HOTKEY {value!r}: F-keys range from F1 to F24.")
            key = 0x70 + number - 1
            labels.append(f"F{number}")
        else:
            raise ConfigError(f"Invalid LARPY_HOTKEY {value!r}: unknown key {part!r}.")
    if key is None:
        raise ConfigError(f"Invalid LARPY_HOTKEY {value!r}: a non-modifier key is required.")
    if not modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN):
        raise ConfigError(
            f"Invalid LARPY_HOTKEY {value!r}: include Ctrl, Alt, or Win to avoid hijacking typing."
        )
    return HotkeySpec(modifiers=modifiers, virtual_key=key, label="+".join(labels))


class GlobalHotkey:
    """Register a system-wide hotkey on Windows and invoke ``callback`` on press."""

    _HOTKEY_ID = 0x4C41  # 'LA'
    _WM_HOTKEY = 0x0312
    _WM_QUIT = 0x0012

    def __init__(self, hotkey: str, callback: Callable[[], None]) -> None:
        self._spec = parse_hotkey(hotkey)
        self._callback = callback
        self._thread: threading.Thread | None = None
        self._thread_id: int | None = None
        self._ready = threading.Event()
        self._stop_requested = threading.Event()
        self.error: str | None = None
        self.active = False

    @property
    def spec(self) -> HotkeySpec:
        return self._spec

    @property
    def supported(self) -> bool:
        return sys.platform == "win32"

    def start(self) -> bool:
        """Register the hotkey and start the message loop. Returns whether it worked."""
        if not self.supported:
            self.error = _unsupported_reason()
            return False
        if self._thread is not None:
            return self.active
        self._thread = threading.Thread(target=self._run, name="larpy-hotkey", daemon=True)
        self._thread.start()
        self._ready.wait(timeout=5.0)
        return self.active

    def stop(self) -> None:
        """Unregister the hotkey and stop the background message loop."""
        self._stop_requested.set()
        thread = self._thread
        if thread is not None and sys.platform == "win32" and self._thread_id is not None:
            with contextlib.suppress(Exception):
                ctypes.windll.user32.PostThreadMessageW(  # type: ignore[attr-defined]
                    self._thread_id, self._WM_QUIT, 0, 0
                )
        if thread is not None and thread is not threading.current_thread():
            thread.join(timeout=3.0)
        self._thread = None
        self.active = False

    def _run(self) -> None:
        if sys.platform != "win32":
            self._ready.set()
            return
        from ctypes import wintypes

        user32 = ctypes.windll.user32
        kernel32 = ctypes.windll.kernel32
        self._thread_id = int(kernel32.GetCurrentThreadId())
        registered = bool(
            user32.RegisterHotKey(
                None,
                self._HOTKEY_ID,
                self._spec.modifiers | MOD_NOREPEAT,
                self._spec.virtual_key,
            )
        )
        if not registered:
            error_code = int(kernel32.GetLastError())
            self.error = (
                f"Could not register global hotkey {self._spec.label} "
                f"(Windows error {error_code}); it may already be in use."
            )
            self._ready.set()
            return
        self.active = True
        self._ready.set()
        message = wintypes.MSG()
        try:
            while not self._stop_requested.is_set():
                result = user32.GetMessageW(ctypes.byref(message), None, 0, 0)
                if result <= 0:
                    break
                if message.message == self._WM_HOTKEY and message.wParam == self._HOTKEY_ID:
                    with contextlib.suppress(Exception):
                        self._callback()
        finally:
            with contextlib.suppress(Exception):
                user32.UnregisterHotKey(None, self._HOTKEY_ID)
            self.active = False
