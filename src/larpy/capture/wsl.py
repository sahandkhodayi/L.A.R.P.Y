"""WSL / WSLg environment detection and capture capability notes."""

from __future__ import annotations

import os
from collections.abc import Mapping
from pathlib import Path

from larpy.ui.desktop.platform_support import detect_is_wsl


def detect_wsl_environment(env: Mapping[str, str] | None = None) -> tuple[bool, bool]:
    """Return ``(is_wsl, wslg_likely)`` without assuming WSLg is a full desktop."""
    source = os.environ if env is None else env
    is_wsl = detect_is_wsl(source)
    if not is_wsl:
        return False, False
    has_display_env = bool(source.get("WAYLAND_DISPLAY") or source.get("DISPLAY"))
    wslg = bool(source.get("WAYLAND_DISPLAY")) or (has_display_env and Path("/mnt/wslg").exists())
    return True, wslg


def wsl_capture_notes(is_wsl: bool, wslg: bool) -> tuple[str, ...]:
    if not is_wsl:
        return ()
    if wslg:
        return (
            "WSLg runs Linux GUI windows through Wayland/XWayland. Captures cover the "
            "Linux display only, not Windows-host applications. Use Import image or run "
            "L.A.R.P.Y. natively on Windows to capture Windows-host pages.",
        )
    return (
        "WSL without WSLg has no Windows desktop capture path. Use Import image, or run "
        "L.A.R.P.Y. natively on Windows for direct screen capture.",
    )
