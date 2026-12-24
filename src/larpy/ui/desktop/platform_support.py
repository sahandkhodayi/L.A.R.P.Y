"""Desktop environment detection and Linux/WSLg backend selection."""

from __future__ import annotations

import importlib
import importlib.util
import os
import sys
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Literal

INSTALL_HINT_LINUX = (
    "Install a pywebview GUI backend: "
    '`pip install -e ".[dev,linux-desktop]"` (Qt + QtWebEngine), or on Ubuntu install '
    "`python3-gi gir1.2-gtk-3.0 gir1.2-webkit2-4.1` and use a venv created with "
    "`--system-site-packages` (GTK + WebKit2)."
)


@dataclass(frozen=True, slots=True)
class DesktopEnvironment:
    """Result of probing whether the desktop shell can launch."""

    platform: str
    is_wsl: bool
    wslg: bool
    display_server: str
    backend: str | None
    backend_label: str
    available: bool
    reason: str | None
    install_hint: str
    global_hotkey_supported: bool
    global_hotkey_reason: str
    notes: tuple[str, ...]

    @property
    def pywebview_gui(self) -> Literal["gtk", "qt"] | None:
        if self.backend == "gtk":
            return "gtk"
        if self.backend == "qt":
            return "qt"
        return None

    @property
    def environment_label(self) -> str:
        if self.platform == "windows":
            return "Windows"
        if self.is_wsl:
            return "WSLg" if self.wslg else "WSL"
        if self.platform == "linux":
            return "Linux"
        return self.platform.capitalize()

    def to_dict(self) -> dict[str, Any]:
        return {
            "platform": self.platform,
            "is_wsl": self.is_wsl,
            "wslg": self.wslg,
            "environment_label": self.environment_label,
            "display_server": self.display_server,
            "backend": self.backend,
            "backend_label": self.backend_label,
            "desktop_backend": self.backend_label,
            "available": self.available,
            "reason": self.reason,
            "global_hotkey_supported": self.global_hotkey_supported,
            "global_hotkey_reason": self.global_hotkey_reason,
            "notes": list(self.notes),
        }


def _read_proc_version() -> str:
    try:
        return Path("/proc/version").read_text(encoding="utf-8", errors="replace").lower()
    except OSError:
        return ""


def detect_is_wsl(
    env: Mapping[str, str] | None = None,
    *,
    proc_version: str | None = None,
) -> bool:
    source = os.environ if env is None else env
    if "WSL_DISTRO_NAME" in source or "WSL_INTEROP" in source:
        return True
    version = _read_proc_version() if proc_version is None else proc_version.lower()
    return "microsoft" in version and "wsl" in version


def _wayland_available(env: Mapping[str, str], runtime_dir: str | None) -> bool:
    wayland = env.get("WAYLAND_DISPLAY", "").strip()
    if not wayland:
        return False
    if os.path.isabs(wayland):
        return Path(wayland).exists()
    runtime = runtime_dir or env.get("XDG_RUNTIME_DIR", "")
    if runtime:
        return (Path(runtime) / wayland).exists()
    return False


def _x11_available(env: Mapping[str, str], x11_dir: Path | None = None) -> bool:
    display = env.get("DISPLAY", "").strip()
    if not display:
        return False
    # Remote / forwarded displays (host:0) cannot be checked locally.
    if not display.startswith(":"):
        return True
    number = display[1:].split(".", 1)[0]
    if not number.isdigit():
        return False
    socket_dir = Path("/tmp/.X11-unix") if x11_dir is None else x11_dir
    return (socket_dir / f"X{int(number)}").exists()


def detect_display_server(
    env: Mapping[str, str] | None = None,
    *,
    runtime_dir: str | None = None,
    x11_dir: Path | None = None,
) -> str:
    source = os.environ if env is None else env
    if _wayland_available(source, runtime_dir):
        return "wayland"
    if _x11_available(source, x11_dir):
        return "x11"
    return "none"


def _gtk_backend_available() -> bool:
    try:
        import gi  # type: ignore[import-not-found]

        gi.require_version("Gtk", "3.0")
        try:
            gi.require_version("WebKit2", "4.1")
        except ValueError:
            gi.require_version("WebKit2", "4.0")
        gi.require_foreign("cairo")
        importlib.import_module("gi.repository.Gtk")
        importlib.import_module("gi.repository.WebKit2")
        return True
    except Exception:
        return False


def _qt_backend_available() -> bool:
    try:
        if importlib.util.find_spec("qtpy") is None:
            return False
        qtpy = importlib.import_module("qtpy")
        importlib.import_module("qtpy.QtCore")
        api_name = str(getattr(qtpy, "API_NAME", ""))
        if not api_name:
            return False
        for module in (
            f"{api_name}.QtWebEngineWidgets",
            "PyQt6.QtWebEngineWidgets",
            "PyQt5.QtWebEngineWidgets",
            "PySide6.QtWebEngineWidgets",
            "PySide2.QtWebEngineWidgets",
        ):
            if importlib.util.find_spec(module) is None:
                continue
            importlib.import_module(module)
            return True
        return False
    except Exception:
        return False


def _default_windows_backend_available() -> bool:
    try:
        import webview  # noqa: F401
    except Exception:
        return False
    return True


def _global_hotkey_reason(platform: str, is_wsl: bool, display_server: str) -> tuple[bool, str]:
    if platform == "windows":
        return True, ""
    if platform == "linux":
        if display_server == "wayland" or is_wsl:
            return (
                False,
                "Global hotkeys are unavailable on Wayland/WSLg. Use in-app shortcuts "
                "(Ctrl+K, Ctrl+Shift+S) while the window is focused.",
            )
        return (
            False,
            "Global hotkeys are not implemented for Linux/X11 in this build. "
            "Use in-app shortcuts (Ctrl+K, Ctrl+Shift+S) while the window is focused.",
        )
    return False, "Global hotkeys are not supported on this platform."


def probe_desktop_environment(
    *,
    platform_name: str | None = None,
    env: Mapping[str, str] | None = None,
    runtime_dir: str | None = None,
    x11_dir: Path | None = None,
    proc_version: str | None = None,
    gtk_available: Callable[[], bool] | None = None,
    qt_available: Callable[[], bool] | None = None,
    windows_available: Callable[[], bool] | None = None,
    wslg_mount: Path | None = None,
) -> DesktopEnvironment:
    """Probe the running platform for a usable desktop window backend."""
    source = os.environ if env is None else env
    platform = sys.platform if platform_name is None else platform_name
    check_gtk = _gtk_backend_available if gtk_available is None else gtk_available
    check_qt = _qt_backend_available if qt_available is None else qt_available
    check_windows = (
        _default_windows_backend_available if windows_available is None else windows_available
    )

    if platform == "win32":
        available = check_windows()
        reason = (
            None
            if available
            else "pywebview is not installed or failed to import for the Windows desktop shell."
        )
        return DesktopEnvironment(
            platform="windows",
            is_wsl=False,
            wslg=False,
            display_server="windows",
            backend="edgechromium" if available else None,
            backend_label="Windows · WebView2" if available else "Windows desktop unavailable",
            available=available,
            reason=reason,
            install_hint=(
                'Install the desktop dependencies with `pip install -e ".[dev]"` and ensure '
                "Microsoft Edge WebView2 Runtime is installed."
            ),
            global_hotkey_supported=True,
            global_hotkey_reason="",
            notes=("Uses native Windows capture dialogs and RegisterHotKey global hotkeys.",),
        )

    if platform.startswith("linux"):
        is_wsl = detect_is_wsl(source, proc_version=proc_version)
        display_server = detect_display_server(source, runtime_dir=runtime_dir, x11_dir=x11_dir)
        wslg_path = Path("/mnt/wslg") if wslg_mount is None else wslg_mount
        wslg = (
            is_wsl
            and display_server != "none"
            and (bool(source.get("WAYLAND_DISPLAY")) or wslg_path.exists())
        )
        notes: list[str] = []
        if wslg:
            notes.append(
                "WSLg displays Linux GUI windows on the Windows desktop. Capturing Windows-host "
                "applications from WSL is not supported; import an image or run L.A.R.P.Y. "
                "natively on Windows to capture host windows."
            )
        hotkey_ok, hotkey_reason = _global_hotkey_reason("linux", is_wsl, display_server)
        if display_server == "none":
            backend_label = "No graphical display"
            return DesktopEnvironment(
                platform="linux",
                is_wsl=is_wsl,
                wslg=False,
                display_server="none",
                backend=None,
                backend_label=backend_label,
                available=False,
                reason=(
                    "No graphical display detected (DISPLAY and WAYLAND_DISPLAY are unavailable)."
                ),
                install_hint=(
                    "Run inside a desktop session (or WSLg) and install a pywebview backend: "
                    + INSTALL_HINT_LINUX
                ),
                global_hotkey_supported=False,
                global_hotkey_reason=hotkey_reason,
                notes=tuple(notes),
            )

        backend: str | None = None
        label = "Desktop backend unavailable"
        if check_gtk():
            backend = "gtk"
            label = "GTK + WebKit2"
        elif check_qt():
            backend = "qt"
            label = "Qt + QtWebEngine"

        if backend is None:
            reason = "No supported pywebview GUI backend found (GTK/WebKit2 or Qt/QtWebEngine)."
            return DesktopEnvironment(
                platform="linux",
                is_wsl=is_wsl,
                wslg=wslg,
                display_server=display_server,
                backend=None,
                backend_label=label,
                available=False,
                reason=reason,
                install_hint=INSTALL_HINT_LINUX,
                global_hotkey_supported=False,
                global_hotkey_reason=hotkey_reason,
                notes=tuple(notes),
            )

        if is_wsl and wslg:
            full_label = f"WSLg · {label}"
        elif is_wsl:
            full_label = f"WSL · {label}"
        else:
            full_label = f"Linux · {label}"
        return DesktopEnvironment(
            platform="linux",
            is_wsl=is_wsl,
            wslg=wslg,
            display_server=display_server,
            backend=backend,
            backend_label=full_label,
            available=True,
            reason=None,
            install_hint=INSTALL_HINT_LINUX,
            global_hotkey_supported=False,
            global_hotkey_reason=hotkey_reason,
            notes=tuple(notes),
        )

    return DesktopEnvironment(
        platform=platform,
        is_wsl=False,
        wslg=False,
        display_server="none",
        backend=None,
        backend_label="Unsupported platform",
        available=False,
        reason=f"Unsupported desktop platform: {platform}.",
        install_hint="Use `larpy --tui` on this platform.",
        global_hotkey_supported=False,
        global_hotkey_reason="Global hotkeys are not supported on this platform.",
        notes=(),
    )


def backend_install_instructions() -> Sequence[str]:
    return (
        'Linux / WSLg (Qt, pip): pip install -e ".[dev,linux-desktop]"',
        "Ubuntu (GTK): sudo apt install python3-gi gir1.2-gtk-3.0 gir1.2-webkit2-4.1",
        "Use a venv created with `python3 -m venv --system-site-packages .venv` for GTK.",
    )
