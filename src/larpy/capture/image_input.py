"""Local image import validation and decoding helpers."""

from __future__ import annotations

import base64
import binascii
import io
import re
from pathlib import Path

from PIL import Image, UnidentifiedImageError

from larpy.capture.base import MAX_IMAGE_BYTES, SUPPORTED_IMAGE_FORMATS
from larpy.errors import CaptureError

_DATA_URL_RE = re.compile(
    r"^data:image/(png|jpe?g|webp|bmp);base64,(?P<data>[A-Za-z0-9+/=\s]+)$",
    re.IGNORECASE,
)


def decode_image_data_url(data_url: str, *, max_bytes: int = MAX_IMAGE_BYTES) -> bytes:
    """Decode a browser FileReader/clipboard data URL with strict validation."""
    if not isinstance(data_url, str):
        raise CaptureError("Image data must be a base64 data URL.")
    candidate = data_url.strip()
    if len(candidate) > max_bytes * 2 + 200:
        raise CaptureError("The pasted/dropped image is too large.")
    match = _DATA_URL_RE.match(candidate)
    if match is None:
        raise CaptureError("Unsupported image data. Use PNG, JPEG, WEBP, or BMP.")
    encoded = match.group("data")
    try:
        decoded = base64.b64decode("".join(encoded.split()), validate=True)
    except (binascii.Error, ValueError) as exc:
        raise CaptureError("The image data is not valid base64.") from exc
    if len(decoded) > max_bytes:
        raise CaptureError(f"The image is too large (maximum {max_bytes // (1024 * 1024)} MB).")
    return decoded


def inspect_image(data: bytes) -> tuple[int, int, str]:
    """Validate image bytes and return ``(width, height, format)`` without modifying them."""
    if not data:
        raise CaptureError("The image is empty.")
    if len(data) > MAX_IMAGE_BYTES:
        raise CaptureError(
            f"The image is too large (maximum {MAX_IMAGE_BYTES // (1024 * 1024)} MB)."
        )
    try:
        with Image.open(io.BytesIO(data)) as image:
            image_format = (image.format or "").upper()
            if image_format not in SUPPORTED_IMAGE_FORMATS:
                raise CaptureError("Unsupported image format. Use PNG, JPEG, WEBP, or BMP.")
            width, height = image.size
            if width <= 0 or height <= 0:
                raise CaptureError("The image has invalid dimensions.")
            if width * height > 60_000_000:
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


def read_image_file(path: Path, *, max_bytes: int = MAX_IMAGE_BYTES) -> bytes:
    """Read a user-selected local image with bounded size and no symlink surprises."""
    candidate = Path(path).expanduser()
    try:
        if not candidate.is_file():
            raise CaptureError("The selected image file does not exist.")
        size = candidate.stat().st_size
        if size > max_bytes:
            raise CaptureError(f"The image is too large (maximum {max_bytes // (1024 * 1024)} MB).")
        data = candidate.read_bytes()
    except CaptureError:
        raise
    except OSError as exc:
        raise CaptureError("Could not read the selected image file.") from exc
    if len(data) > max_bytes:
        raise CaptureError(f"The image is too large (maximum {max_bytes // (1024 * 1024)} MB).")
    return data
