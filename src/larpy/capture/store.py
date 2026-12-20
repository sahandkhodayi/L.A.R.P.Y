"""Managed local capture files, hashing, validation, and preview data URLs."""

from __future__ import annotations

import base64
import contextlib
import hashlib
import io
import os
import re
from datetime import UTC
from pathlib import Path

from PIL import Image, UnidentifiedImageError

from larpy.capture.base import (
    MAX_IMAGE_BYTES,
    MAX_IMAGE_PIXELS,
    SUPPORTED_IMAGE_FORMATS,
    CaptureResult,
    RawCapture,
    format_source_label,
)
from larpy.errors import CaptureError

_CAPTURE_ID_RE = re.compile(r"^[a-f0-9]{32}$")
_FORMAT_EXTENSIONS = {
    "PNG": ".png",
    "JPEG": ".jpg",
    "WEBP": ".webp",
    "BMP": ".bmp",
}


def validate_image_bytes(data: bytes) -> tuple[int, int, str]:
    """Validate image bytes with Pillow and return ``(width, height, format)``."""
    if not data:
        raise CaptureError("The selected image is empty.")
    if len(data) > MAX_IMAGE_BYTES:
        limit_mb = MAX_IMAGE_BYTES // (1024 * 1024)
        raise CaptureError(f"The image is too large (maximum {limit_mb} MB).")
    try:
        with Image.open(io.BytesIO(data)) as image:
            image_format = (image.format or "").upper()
            if image_format not in SUPPORTED_IMAGE_FORMATS:
                raise CaptureError("Unsupported image format. Use PNG, JPEG, WEBP, or BMP.")
            width, height = image.size
            if width <= 0 or height <= 0:
                raise CaptureError("The image has invalid dimensions.")
            if width * height > MAX_IMAGE_PIXELS:
                raise CaptureError("The image dimensions are too large to process safely.")
            image.verify()
        with Image.open(io.BytesIO(data)) as image:
            image.load()
            width, height = image.size
    except CaptureError:
        raise
    except (UnidentifiedImageError, OSError, ValueError, SyntaxError) as exc:
        raise CaptureError("The file is not a valid or readable image.") from exc
    return width, height, image_format


def encode_preview_data_url(data: bytes, *, max_dimension: int = 1500, quality: int = 82) -> str:
    """Build a bounded local JPEG/PNG data URL for preview in the desktop UI."""
    try:
        with Image.open(io.BytesIO(data)) as image:
            image.load()
            if image.mode in ("RGBA", "LA") or (image.mode == "P" and "transparency" in image.info):
                rgba = image.convert("RGBA")
                background = Image.new("RGB", rgba.size, (8, 11, 15))
                background.paste(rgba, mask=rgba.split()[-1])
                preview = background
            else:
                preview = image.convert("RGB")
            preview.thumbnail((max_dimension, max_dimension))
            buffer = io.BytesIO()
            preview.save(buffer, format="JPEG", quality=quality, optimize=True)
            encoded = base64.b64encode(buffer.getvalue()).decode("ascii")
            return f"data:image/jpeg;base64,{encoded}"
    except Exception as exc:
        raise CaptureError("Could not prepare the image preview.") from exc


def _restrict_dir(path: Path) -> None:
    if os.name == "posix":
        with contextlib.suppress(OSError):
            path.chmod(0o700)


def _restrict_file(path: Path) -> None:
    if os.name == "posix":
        with contextlib.suppress(OSError):
            path.chmod(0o600)


def _new_capture_id() -> str:
    import uuid

    return uuid.uuid4().hex


class CaptureStore:
    """Stores local capture images in private temp and optional saved folders."""

    def __init__(self, base_dir: Path) -> None:
        self._base_dir = Path(base_dir).expanduser()
        self._temp_dir = self._base_dir / "temp"
        self._saved_dir = self._base_dir / "saved"
        for directory in (self._base_dir, self._temp_dir, self._saved_dir):
            directory.mkdir(parents=True, exist_ok=True)
            _restrict_dir(directory)

    @property
    def temp_dir(self) -> Path:
        return self._temp_dir

    @property
    def saved_dir(self) -> Path:
        return self._saved_dir

    def save_raw(
        self,
        raw: RawCapture,
        *,
        source_label: str | None = None,
        display_backend: str = "",
    ) -> CaptureResult:
        width, height, image_format = validate_image_bytes(raw.image_bytes)
        capture_id = _new_capture_id()
        extension = _FORMAT_EXTENSIONS[image_format]
        path = self._temp_dir / f"{capture_id}{extension}"
        try:
            path.write_bytes(raw.image_bytes)
        except OSError as exc:
            raise CaptureError("Could not save the captured image locally.") from exc
        _restrict_file(path)
        captured_at = raw.captured_at.astimezone(UTC)
        label = source_label or format_source_label(
            raw.source_kind, captured_at, raw.original_filename
        )
        return CaptureResult(
            capture_id=capture_id,
            image_path=path,
            width=width,
            height=height,
            sha256=hashlib.sha256(raw.image_bytes).hexdigest(),
            source_kind=raw.source_kind,
            source_label=label,
            captured_at=captured_at,
            method=raw.method,
            display_backend=raw.display_backend or display_backend,
            region=raw.region,
            original_filename=raw.original_filename,
        )

    def _validate_id(self, capture_id: str) -> str:
        if not isinstance(capture_id, str) or not _CAPTURE_ID_RE.match(capture_id):
            raise CaptureError("Invalid capture reference.")
        return capture_id

    def temp_path(self, capture_id: str) -> Path | None:
        capture = self._validate_id(capture_id)
        for extension in _FORMAT_EXTENSIONS.values():
            candidate = self._temp_dir / f"{capture}{extension}"
            if candidate.is_file():
                return candidate
        return None

    def saved_path(self, capture_id: str) -> Path | None:
        capture = self._validate_id(capture_id)
        for extension in _FORMAT_EXTENSIONS.values():
            candidate = self._saved_dir / f"{capture}{extension}"
            if candidate.is_file():
                return candidate
        return None

    def require_temp_path(self, capture_id: str) -> Path:
        path = self.temp_path(capture_id)
        if path is None:
            raise CaptureError(
                "The captured image is no longer available. Capture or import it again."
            )
        return path

    def image_bytes(self, path: Path) -> bytes:
        try:
            return path.read_bytes()
        except OSError as exc:
            raise CaptureError("Could not read the local image file.") from exc

    def preview_data_url_for_path(self, path: Path) -> str:
        return encode_preview_data_url(self.image_bytes(path))

    def preview_data_url(self, capture_id: str) -> str:
        path = self.temp_path(capture_id) or self.saved_path(capture_id)
        if path is None:
            raise CaptureError("The captured image is no longer available.")
        return self.preview_data_url_for_path(path)

    def persist(self, capture_id: str) -> Path:
        """Move a temp capture into saved storage, returning its persistent path."""
        capture = self._validate_id(capture_id)
        existing = self.saved_path(capture)
        if existing is not None:
            return existing
        path = self.require_temp_path(capture)
        destination = self._saved_dir / path.name
        try:
            path.replace(destination)
        except OSError as exc:
            raise CaptureError("Could not save the source image locally.") from exc
        _restrict_file(destination)
        return destination

    def discard(self, capture_id: str) -> bool:
        capture = self._validate_id(capture_id)
        removed = False
        for extension in _FORMAT_EXTENSIONS.values():
            candidate = self._temp_dir / f"{capture}{extension}"
            if candidate.is_file():
                with contextlib.suppress(OSError):
                    candidate.unlink()
                    removed = True
        return removed

    def discard_saved_path(self, image_path: str | None) -> bool:
        """Delete a saved image only when it lives inside the managed saved folder."""
        if not image_path:
            return False
        try:
            candidate = Path(image_path).resolve()
            saved_root = self._saved_dir.resolve()
            candidate.relative_to(saved_root)
        except (OSError, ValueError):
            return False
        if not candidate.is_file():
            return False
        with contextlib.suppress(OSError):
            candidate.unlink()
            return True
        return False

    def cleanup_temp(self) -> int:
        """Delete all temporary screenshots (called on startup/shutdown or explicit clear)."""
        removed = 0
        if not self._temp_dir.is_dir():
            return 0
        for candidate in self._temp_dir.iterdir():
            if candidate.is_file():
                with contextlib.suppress(OSError):
                    candidate.unlink()
                    removed += 1
        return removed

    def clear_saved(self) -> int:
        removed = 0
        if not self._saved_dir.is_dir():
            return 0
        for candidate in self._saved_dir.iterdir():
            if candidate.is_file():
                with contextlib.suppress(OSError):
                    candidate.unlink()
                    removed += 1
        return removed
