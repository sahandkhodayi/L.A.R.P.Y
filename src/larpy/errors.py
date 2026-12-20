"""Application error hierarchy.

Every error message in this module is written to be safe to display to the
user: provider errors never include credentials or raw request headers.
"""

from __future__ import annotations


class LarpyError(Exception):
    """Base class for expected, user-facing L.A.R.P.Y. errors."""


class ConfigError(LarpyError):
    """Invalid or missing configuration."""


class InvalidInputError(LarpyError):
    """Invalid user input (for example, an empty message or bad model id)."""


class StorageError(LarpyError):
    """Local persistence failure."""


class ConversationNotFoundError(LarpyError):
    """The requested conversation does not exist."""


class DesktopError(LarpyError):
    """Desktop shell backend failure."""


class CaptureError(LarpyError):
    """Local screen capture or image import failure."""


class OcrError(LarpyError):
    """Local OCR processing failure."""


class OcrUnavailableError(OcrError):
    """No usable OCR engine/interpreter is configured."""


class OcrTimeoutError(OcrError):
    """OCR initialization or recognition exceeded its timeout."""


class ExtractionNotFoundError(LarpyError):
    """The requested reading/extraction record does not exist."""


class ProviderError(LarpyError):
    """Base class for chat provider failures."""

    def __init__(self, message: str, *, status_code: int | None = None) -> None:
        super().__init__(message)
        self.status_code = status_code


class ProviderAuthError(ProviderError):
    """The provider rejected the API key (HTTP 401/403)."""


class ProviderRateLimitError(ProviderError):
    """The provider rate-limited the request (HTTP 429)."""

    def __init__(self, message: str, *, retry_after: float | None = None) -> None:
        super().__init__(message, status_code=429)
        self.retry_after = retry_after


class ProviderConnectionError(ProviderError):
    """Network failure, timeout, or interrupted connection."""


class ProviderResponseError(ProviderError):
    """The provider returned an error status or a malformed/empty response."""
