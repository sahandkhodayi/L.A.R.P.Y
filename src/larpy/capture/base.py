"""Platform-independent capture types and interfaces (local only)."""

from __future__ import annotations

from dataclasses import dataclass, field
from datetime import UTC, datetime
from pathlib import Path
from typing import Any, Protocol

MAX_IMAGE_BYTES = 25 * 1024 * 1024
MAX_IMAGE_PIXELS = 60_000_000
SUPPORTED_IMAGE_FORMATS = frozenset({"PNG", "JPEG", "WEBP", "BMP"})


@dataclass(frozen=True, slots=True)
class CaptureCapabilities:
    """What local capture/import paths are available on this system."""

    platform: str
    region: bool
    fullscreen: bool
    image_import: bool = True
    clipboard_paste: bool = True
    drag_drop: bool = True
    methods: tuple[str, ...] = ()
    notes: tuple[str, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "platform": self.platform,
            "region": self.region,
            "fullscreen": self.fullscreen,
            "image_import": self.image_import,
            "clipboard_paste": self.clipboard_paste,
            "drag_drop": self.drag_drop,
            "methods": list(self.methods),
            "notes": list(self.notes),
        }


@dataclass(frozen=True, slots=True)
class RawCapture:
    """Image bytes produced by a capture adapter (still in memory)."""

    image_bytes: bytes
    image_format: str
    width: int
    height: int
    source_kind: str
    method: str
    display_backend: str = ""
    region: tuple[int, int, int, int] | None = None
    captured_at: datetime = field(default_factory=lambda: datetime.now(UTC))
    original_filename: str | None = None


@dataclass(frozen=True, slots=True)
class CaptureResult:
    """A managed local capture stored under the L.A.R.P.Y. data directory."""

    capture_id: str
    image_path: Path
    width: int
    height: int
    sha256: str
    source_kind: str
    source_label: str
    captured_at: datetime
    method: str
    display_backend: str
    region: tuple[int, int, int, int] | None = None
    original_filename: str | None = None

    def to_public_dict(self) -> dict[str, Any]:
        return {
            "capture_id": self.capture_id,
            "width": self.width,
            "height": self.height,
            "source_kind": self.source_kind,
            "source_label": self.source_label,
            "captured_at": self.captured_at.isoformat(),
            "method": self.method,
            "display_backend": self.display_backend,
        }


class ScreenCaptureAdapter(Protocol):
    """Platform-specific local capture backend."""

    @property
    def name(self) -> str: ...

    def capabilities(self) -> CaptureCapabilities: ...

    def capture_fullscreen(self) -> RawCapture: ...

    def capture_region(self) -> RawCapture | None: ...


def format_capture_time(value: datetime) -> str:
    return value.astimezone().strftime("%H:%M")


def format_source_label(
    source_kind: str, captured_at: datetime, original_filename: str | None = None
) -> str:
    """Human-readable source reference shown in the reader and chat."""
    time_text = format_capture_time(captured_at)
    if source_kind == "screen_region":
        return f"Captured page · {time_text}"
    if source_kind == "screen_full":
        return f"Full screen capture · {time_text}"
    if source_kind == "clipboard":
        return f"Clipboard image · {time_text}"
    if source_kind == "image_file":
        if original_filename:
            normalized = original_filename.replace("\\", "/").rstrip("/")
            safe_name = normalized.rsplit("/", 1)[-1][:60]
            safe_name = "".join(ch for ch in safe_name if ord(ch) >= 32 and ord(ch) != 127)
            return f"Imported image · {safe_name or 'image'} · {time_text}"
        return f"Imported image · {time_text}"
    return f"Captured image · {time_text}"
