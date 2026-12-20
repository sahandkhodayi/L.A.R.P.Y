"""High-level local capture facade combining platform adapters and managed storage."""

from __future__ import annotations

import os
import shutil
import sys
from collections.abc import Callable, Mapping
from datetime import UTC, datetime
from pathlib import Path

from larpy.capture.base import (
    CaptureCapabilities,
    CaptureResult,
    RawCapture,
    ScreenCaptureAdapter,
    format_source_label,
)
from larpy.capture.image_input import decode_image_data_url, inspect_image, read_image_file
from larpy.capture.linux import LinuxCaptureAdapter
from larpy.capture.store import CaptureStore
from larpy.capture.windows import WindowsCaptureAdapter
from larpy.errors import CaptureError


class NullCaptureAdapter:
    """Adapter used on platforms without implemented screen capture."""

    name = "none"

    def __init__(self, platform: str) -> None:
        self._platform = platform

    def capabilities(self) -> CaptureCapabilities:
        return CaptureCapabilities(
            platform=self._platform,
            region=False,
            fullscreen=False,
            methods=(),
            notes=(
                "Screen capture is not implemented on this platform. Use Import image "
                "(file, drag-and-drop, or clipboard paste).",
            ),
        )

    def capture_fullscreen(self) -> RawCapture:
        raise CaptureError("Screen capture is not available on this platform. Use Import image.")

    def capture_region(self) -> RawCapture | None:
        raise CaptureError("Screen capture is not available on this platform. Use Import image.")


class CaptureManager:
    """Owns local image acquisition, temp-file lifecycle, and capability reporting."""

    def __init__(
        self,
        store: CaptureStore,
        adapter: ScreenCaptureAdapter,
        *,
        display_backend: str = "",
    ) -> None:
        self._store = store
        self._adapter = adapter
        self._display_backend = display_backend

    @property
    def store(self) -> CaptureStore:
        return self._store

    @property
    def adapter_name(self) -> str:
        return self._adapter.name

    def capabilities(self) -> CaptureCapabilities:
        base = self._adapter.capabilities()
        return CaptureCapabilities(
            platform=base.platform,
            region=base.region,
            fullscreen=base.fullscreen,
            image_import=True,
            clipboard_paste=True,
            drag_drop=True,
            methods=base.methods,
            notes=base.notes,
        )

    def cleanup_temp(self) -> int:
        return self._store.cleanup_temp()

    def capture_page(self, *, prefer_region: bool = True) -> CaptureResult | None:
        """Capture a user-selected region (or full screen when region selection is unavailable)."""
        capabilities = self._adapter.capabilities()
        if prefer_region and capabilities.region:
            raw = self._adapter.capture_region()
            if raw is None:
                return None
        elif capabilities.fullscreen:
            raw = self._adapter.capture_fullscreen()
        else:
            notes = " ".join(capabilities.notes)
            raise CaptureError(
                "Screen capture is not available on this system. "
                f"{notes} Use Import image (file picker, drag-and-drop, or clipboard paste)."
            )
        return self._store.save_raw(raw, display_backend=self._display_backend)

    def capture_fullscreen(self) -> CaptureResult:
        if not self._adapter.capabilities().fullscreen:
            raise CaptureError(
                "Full-screen capture is not available on this system. Use Import image."
            )
        raw = self._adapter.capture_fullscreen()
        return self._store.save_raw(raw, display_backend=self._display_backend)

    def import_file(self, path: Path) -> CaptureResult:
        source_path = Path(path).expanduser()
        data = read_image_file(source_path)
        width, height, image_format = inspect_image(data)
        now = datetime.now(UTC)
        raw = RawCapture(
            image_bytes=data,
            image_format=image_format,
            width=width,
            height=height,
            source_kind="image_file",
            method="image-import",
            display_backend=self._display_backend or "Image import",
            captured_at=now,
            original_filename=source_path.name,
        )
        label = format_source_label("image_file", now, source_path.name)
        return self._store.save_raw(raw, source_label=label, display_backend=self._display_backend)

    def import_data_url(
        self,
        data_url: str,
        *,
        filename: str | None = None,
        source_kind: str = "image_file",
    ) -> CaptureResult:
        if source_kind not in ("image_file", "clipboard"):
            raise CaptureError("Unsupported image source.")
        data = decode_image_data_url(data_url)
        width, height, image_format = inspect_image(data)
        now = datetime.now(UTC)
        safe_filename: str | None = None
        if source_kind == "image_file" and filename:
            safe_filename = Path(filename).name[:120]
        raw = RawCapture(
            image_bytes=data,
            image_format=image_format,
            width=width,
            height=height,
            source_kind=source_kind,
            method="clipboard-paste" if source_kind == "clipboard" else "image-import",
            display_backend=self._display_backend or "Image import",
            captured_at=now,
            original_filename=safe_filename,
        )
        label = format_source_label(source_kind, now, safe_filename)
        return self._store.save_raw(raw, source_label=label, display_backend=self._display_backend)

    def preview_data_url(self, capture_id: str) -> str:
        return self._store.preview_data_url(capture_id)

    def preview_data_url_for_saved_path(self, path: Path) -> str:
        return self._store.preview_data_url_for_path(path)

    def temp_path(self, capture_id: str) -> Path | None:
        return self._store.temp_path(capture_id)

    def require_temp_path(self, capture_id: str) -> Path:
        return self._store.require_temp_path(capture_id)

    def persist(self, capture_id: str) -> Path:
        return self._store.persist(capture_id)

    def discard(self, capture_id: str) -> bool:
        return self._store.discard(capture_id)

    def discard_saved_path(self, image_path: str | None) -> bool:
        return self._store.discard_saved_path(image_path)

    def clear_saved(self) -> int:
        return self._store.clear_saved()


def create_capture_manager(
    store: CaptureStore,
    *,
    platform_name: str | None = None,
    env: Mapping[str, str] | None = None,
    which: Callable[[str], str | None] = shutil.which,
    tk_tools_available: bool | None = None,
    display_backend: str = "",
    adapter: ScreenCaptureAdapter | None = None,
) -> CaptureManager:
    platform = sys.platform if platform_name is None else platform_name
    if adapter is None:
        if platform == "win32":
            adapter = WindowsCaptureAdapter(display_backend=display_backend or "Windows desktop")
        elif platform.startswith("linux"):
            adapter = LinuxCaptureAdapter(
                env=env if env is not None else os.environ,
                which=which,
                tk_tools_available=tk_tools_available,
                display_backend=display_backend or "Linux desktop",
            )
        else:
            adapter = NullCaptureAdapter(platform)
    return CaptureManager(store, adapter, display_backend=display_backend)
