"""Windows-native local screen capture (Pillow ImageGrab + Tk region overlay)."""

from __future__ import annotations

import contextlib
import ctypes
import io
import sys
import tempfile
from datetime import UTC, datetime
from pathlib import Path

from larpy.capture.base import CaptureCapabilities, RawCapture
from larpy.capture.selector_runner import select_region_with_tk, tkinter_available
from larpy.capture.store import validate_image_bytes
from larpy.errors import CaptureError


def enable_windows_dpi_awareness() -> None:
    """Request per-monitor DPI awareness so captures use physical pixels."""
    if sys.platform != "win32":
        return
    with contextlib.suppress(Exception):
        ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
        return
    with contextlib.suppress(Exception):
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
        return
    with contextlib.suppress(Exception):
        ctypes.windll.user32.SetProcessDPIAware()


class WindowsCaptureAdapter:
    """User-initiated Windows capture over the full virtual desktop (multi-monitor)."""

    name = "windows"

    def __init__(self, *, display_backend: str = "Windows desktop") -> None:
        self._display_backend = display_backend

    def _tools_available(self) -> tuple[bool, bool]:
        try:
            from PIL import ImageGrab  # noqa: F401
        except Exception:
            grab_ok = False
        else:
            grab_ok = sys.platform == "win32"
        return grab_ok, tkinter_available()

    def capabilities(self) -> CaptureCapabilities:
        grab_ok, tk_ok = self._tools_available()
        notes: list[str] = []
        if not grab_ok:
            notes.append("Windows screen capture requires Pillow ImageGrab on Windows.")
        if not tk_ok:
            notes.append("Region selection overlay (Tkinter) is unavailable; full-screen only.")
        return CaptureCapabilities(
            platform="windows",
            region=bool(grab_ok and tk_ok),
            fullscreen=bool(grab_ok),
            methods=tuple(
                method
                for method, ok in (
                    ("windows-imagegrab-region", bool(grab_ok and tk_ok)),
                    ("windows-imagegrab-fullscreen", bool(grab_ok)),
                )
                if ok
            ),
            notes=tuple(notes),
        )

    def _grab_full_image(self) -> tuple[object, bytes]:
        if sys.platform != "win32":
            raise CaptureError("Windows screen capture is only available on Windows.")
        enable_windows_dpi_awareness()
        try:
            from PIL import ImageGrab

            image = ImageGrab.grab(all_screens=True)
        except Exception as exc:
            raise CaptureError(
                "Windows screen capture failed. Check display access and try again."
            ) from exc
        buffer = io.BytesIO()
        try:
            image.save(buffer, format="PNG")
        except OSError as exc:
            raise CaptureError("Could not encode the captured screen image.") from exc
        return image, buffer.getvalue()

    def capture_fullscreen(self) -> RawCapture:
        image, png_bytes = self._grab_full_image()
        width, height, _ = validate_image_bytes(png_bytes)
        return RawCapture(
            image_bytes=png_bytes,
            image_format="PNG",
            width=width,
            height=height,
            source_kind="screen_full",
            method="windows-imagegrab-fullscreen",
            display_backend=self._display_backend,
            captured_at=datetime.now(UTC),
        )

    def capture_region(self) -> RawCapture | None:
        if not self.capabilities().region:
            raise CaptureError("Region selection is unavailable on this Windows setup.")
        image, full_png = self._grab_full_image()
        with tempfile.TemporaryDirectory(prefix="larpy-region-") as temp_dir:
            screenshot_path = Path(temp_dir) / "full.png"
            screenshot_path.write_bytes(full_png)
            region = select_region_with_tk(screenshot_path)
        if region is None:
            return None
        x, y, width, height = region
        try:
            cropped = image.crop((x, y, x + width, y + height))  # type: ignore[attr-defined]
        except Exception as exc:
            raise CaptureError("Could not crop the selected region.") from exc
        buffer = io.BytesIO()
        cropped.save(buffer, format="PNG")
        cropped_bytes = buffer.getvalue()
        final_width, final_height, _ = validate_image_bytes(cropped_bytes)
        return RawCapture(
            image_bytes=cropped_bytes,
            image_format="PNG",
            width=final_width,
            height=final_height,
            source_kind="screen_region",
            method="windows-imagegrab-region",
            display_backend=self._display_backend,
            region=region,
            captured_at=datetime.now(UTC),
        )
