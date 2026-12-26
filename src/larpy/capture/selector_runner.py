"""Selected-region overlay helpers invoked in a subprocess."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from larpy.errors import CaptureError


def tkinter_available() -> bool:
    """Whether Tkinter + Pillow ImageTk can be imported for the overlay."""
    try:
        import tkinter  # noqa: F401

        from PIL import ImageTk  # noqa: F401
    except Exception:
        return False
    return True


def display_available_for_tk(env: dict[str, str] | None = None) -> bool:
    source = os.environ if env is None else env
    return bool(source.get("DISPLAY") or source.get("WAYLAND_DISPLAY"))


def select_region_with_tk(
    image_path: Path, *, timeout: float = 600.0
) -> tuple[int, int, int, int] | None:
    """Run the selector helper subprocess against an already captured screenshot."""
    if not tkinter_available():
        raise CaptureError(
            "Region selection is unavailable because Tkinter/Pillow ImageTk is missing."
        )
    if not display_available_for_tk():
        raise CaptureError("Region selection requires a graphical display.")
    with tempfile.TemporaryDirectory(prefix="larpy-select-") as temp_dir:
        output_path = Path(temp_dir) / "region.json"
        env = dict(os.environ)
        # Prevent Tkinter from trying to use a headless-friendly backend incorrectly.
        env.setdefault("PYTHONUTF8", "1")
        try:
            command = [sys.executable]
            if getattr(sys, "frozen", False):
                command.append("--larpy-region-selector")
            else:
                command.extend(["-m", "larpy.capture.selector"])
            command.extend([str(image_path), str(output_path)])
            completed = subprocess.run(
                command,
                capture_output=True,
                timeout=timeout,
                check=False,
                env=env,
            )
        except subprocess.TimeoutExpired as exc:
            raise CaptureError("Region selection timed out.") from exc
        except OSError as exc:
            raise CaptureError("Could not open the region selection overlay.") from exc
        if not output_path.is_file():
            detail = completed.stderr.decode("utf-8", errors="replace").strip().splitlines()
            suffix = f" ({detail[-1][:160]})" if detail else ""
            raise CaptureError(f"Region selection failed{suffix}.")
        try:
            payload = json.loads(output_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            raise CaptureError("Region selection returned an invalid result.") from exc
        if not isinstance(payload, dict) or payload.get("cancelled"):
            return None
        if completed.returncode != 0:
            return None
        try:
            x = int(payload["x"])
            y = int(payload["y"])
            width = int(payload["width"])
            height = int(payload["height"])
        except (KeyError, TypeError, ValueError) as exc:
            raise CaptureError("Region selection returned an invalid region.") from exc
        if width < 4 or height < 4:
            return None
        return x, y, width, height
