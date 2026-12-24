"""Optional local CPU speech-to-text adapter.

The default L.A.R.P.Y. chat route is text-only. Voice input is implemented as
a separate adapter boundary around that text model: browser speech recognition
(where the runtime provides it) or this optional local ``faster-whisper`` CPU
engine. Audio is only transcribed locally here and is never uploaded.
"""

from __future__ import annotations

import base64
import binascii
import contextlib
import importlib.util
import os
import re
import tempfile
import threading
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from larpy.errors import InvalidInputError, LarpyError

DEFAULT_WHISPER_MODEL = "base"
MAX_AUDIO_BYTES = 25 * 1024 * 1024
SUPPORTED_AUDIO_MIME_TYPES = (
    "audio/webm",
    "audio/ogg",
    "audio/wav",
    "audio/x-wav",
    "audio/mp4",
    "audio/mpeg",
)
VOICE_INSTALL_HINT = 'pip install -e ".[voice]"'

_MODEL_RE = re.compile(r"^[A-Za-z0-9._/-]{1,120}$")
_LANGUAGE_RE = re.compile(r"^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$")
_MIME_EXTENSIONS = {
    "audio/webm": ".webm",
    "audio/ogg": ".ogg",
    "audio/wav": ".wav",
    "audio/x-wav": ".wav",
    "audio/mp4": ".m4a",
    "audio/mpeg": ".mp3",
}


class SpeechRecognitionError(LarpyError):
    """Speech input could not be transcribed."""


class SpeechUnavailableError(SpeechRecognitionError):
    """No local speech recognition engine is installed."""


@dataclass(frozen=True, slots=True)
class SpeechStatus:
    """Non-secret capability report for local speech recognition."""

    available: bool
    engine: str | None
    model: str | None
    local: bool
    reason: str | None
    install_hint: str | None

    def to_dict(self) -> dict[str, Any]:
        return {
            "available": self.available,
            "engine": self.engine,
            "model": self.model,
            "local": self.local,
            "reason": self.reason,
            "install_hint": self.install_hint,
        }


def _default_model_name(env: Mapping[str, str] | None = None) -> str:
    source = os.environ if env is None else env
    raw = source.get("LARPY_WHISPER_MODEL", DEFAULT_WHISPER_MODEL).strip()
    if not raw or not _MODEL_RE.match(raw):
        return DEFAULT_WHISPER_MODEL
    return raw


def _faster_whisper_available() -> bool:
    try:
        return importlib.util.find_spec("faster_whisper") is not None
    except (ImportError, ValueError):
        return False


def _load_faster_whisper_model(model_name: str) -> Any:
    from faster_whisper import WhisperModel  # type: ignore[import-not-found]

    # CPU-only by design: no CUDA or local GPU is required.
    return WhisperModel(model_name, device="cpu", compute_type="int8")


def _validate_language(language: str | None) -> str | None:
    if language is None:
        return None
    candidate = language.strip()
    if not candidate:
        return None
    if not _LANGUAGE_RE.match(candidate):
        raise InvalidInputError("Speech language code is not valid.")
    return candidate


def decode_audio_payload(data_url: Any, mime_type: Any = None) -> tuple[bytes, str]:
    """Decode a base64 audio payload (optionally a ``data:`` URL) safely."""
    if not isinstance(data_url, str) or not data_url.strip():
        raise InvalidInputError("Audio data is missing.")
    raw = data_url.strip()
    header_mime: str | None = None
    if raw.startswith("data:"):
        header, separator, encoded = raw.partition(",")
        if not separator or ";base64" not in header.lower():
            raise InvalidInputError("Audio data URL must be base64 encoded.")
        header_mime = header[5:].split(";", 1)[0].strip().lower() or None
        raw = encoded.strip()
    if len(raw) > MAX_AUDIO_BYTES * 2:
        raise InvalidInputError("Audio recording is too large.")
    chosen_mime = ""
    if isinstance(mime_type, str):
        chosen_mime = mime_type.split(";", 1)[0].strip().lower()
    if not chosen_mime and header_mime:
        chosen_mime = header_mime
    if chosen_mime not in SUPPORTED_AUDIO_MIME_TYPES:
        raise InvalidInputError("Unsupported audio recording format.")
    try:
        audio = base64.b64decode(raw, validate=True)
    except (binascii.Error, ValueError) as exc:
        raise InvalidInputError("Audio data is not valid base64.") from exc
    if not audio:
        raise InvalidInputError("Audio recording is empty.")
    if len(audio) > MAX_AUDIO_BYTES:
        raise InvalidInputError("Audio recording is too large.")
    return audio, chosen_mime


class LocalWhisperTranscriber:
    """Lazy CPU-only faster-whisper transcriber. Never uploads audio."""

    def __init__(
        self,
        *,
        model_name: str | None = None,
        available: Callable[[], bool] | None = None,
        model_loader: Callable[[str], Any] | None = None,
        env: Mapping[str, str] | None = None,
    ) -> None:
        self._model_name = (
            _default_model_name(env) if model_name is None else _validate_model_name(model_name)
        )
        self._available = _faster_whisper_available if available is None else available
        self._model_loader = _load_faster_whisper_model if model_loader is None else model_loader
        self._model: Any | None = None
        self._lock = threading.Lock()

    def status(self) -> SpeechStatus:
        if not self._available():
            return SpeechStatus(
                available=False,
                engine=None,
                model=self._model_name,
                local=True,
                reason=(
                    "Optional local speech recognition (faster-whisper) is not installed. "
                    "Install it to transcribe microphone recordings on this device's CPU."
                ),
                install_hint=VOICE_INSTALL_HINT,
            )
        return SpeechStatus(
            available=True,
            engine="faster-whisper (local CPU)",
            model=self._model_name,
            local=True,
            reason=None,
            install_hint=None,
        )

    def _get_model(self) -> Any:
        if self._model is None:
            self._model = self._model_loader(self._model_name)
        return self._model

    def transcribe(
        self, audio: bytes, mime_type: str, language: str | None = None
    ) -> dict[str, Any]:
        if not self._available():
            status = self.status()
            raise SpeechUnavailableError(
                status.reason or "Local speech recognition is unavailable."
            )
        normalized_language = _validate_language(language)
        extension = _MIME_EXTENSIONS.get(mime_type.split(";", 1)[0].strip().lower())
        if extension is None:
            raise InvalidInputError("Unsupported audio recording format.")
        with self._lock:
            model = self._get_model()
            temp_path: Path | None = None
            try:
                with tempfile.NamedTemporaryFile(suffix=extension, delete=False) as handle:
                    handle.write(audio)
                    temp_path = Path(handle.name)
                segments, _info = model.transcribe(
                    str(temp_path),
                    language=normalized_language,
                    vad_filter=True,
                )
                text = "".join(str(getattr(segment, "text", "")) for segment in segments).strip()
            except LarpyError:
                raise
            except Exception as exc:  # noqa: BLE001 - upstream engine errors vary
                raise SpeechRecognitionError(
                    f"Local speech recognition failed ({type(exc).__name__})."
                ) from exc
            finally:
                if temp_path is not None:
                    with contextlib.suppress(OSError):
                        temp_path.unlink(missing_ok=True)
        return {
            "text": text,
            "engine": "faster-whisper (local CPU)",
            "model": self._model_name,
            "local": True,
            "language": normalized_language,
        }


def _validate_model_name(value: str) -> str:
    candidate = value.strip()
    if not candidate or not _MODEL_RE.match(candidate):
        raise InvalidInputError("Whisper model name is not valid.")
    return candidate


def create_speech_transcriber(
    env: Mapping[str, str] | None = None,
) -> LocalWhisperTranscriber:
    """Create the optional local transcriber without importing heavy dependencies."""
    return LocalWhisperTranscriber(env=env)
