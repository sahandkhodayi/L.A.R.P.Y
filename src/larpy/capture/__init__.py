"""Local screen capture and image import."""

from __future__ import annotations

from larpy.capture.base import (
    CaptureCapabilities,
    CaptureResult,
    RawCapture,
    ScreenCaptureAdapter,
    format_source_label,
)
from larpy.capture.manager import CaptureManager, create_capture_manager
from larpy.capture.store import CaptureStore

__all__ = [
    "CaptureCapabilities",
    "CaptureManager",
    "CaptureResult",
    "CaptureStore",
    "RawCapture",
    "ScreenCaptureAdapter",
    "create_capture_manager",
    "format_source_label",
]
