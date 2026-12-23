"""Desktop (pywebview) interface for L.A.R.P.Y."""

from __future__ import annotations

from typing import Any


def __getattr__(name: str) -> Any:
    # Import lazily so capture/platform modules can import platform_support
    # without triggering the desktop shell's capture imports (circular import).
    if name == "run_desktop":
        from larpy.ui.desktop.shell import run_desktop

        return run_desktop
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


__all__ = ["run_desktop"]
