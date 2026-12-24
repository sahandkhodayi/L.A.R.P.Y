"""Local desktop window/UI preferences (never stores API keys)."""

from __future__ import annotations

import contextlib
import json
import math
import os
import re
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

DEFAULT_WIDTH = 1080
DEFAULT_HEIGHT = 720
COMPACT_WIDTH = 380
COMPACT_HEIGHT = 560
MIN_WIDTH = 380
MAX_WIDTH = 2200
MIN_HEIGHT = 460
MAX_HEIGHT = 1600
VALID_THEMES = ("midnight", "phosphor", "amber")
VALID_VOICE_ENGINES = ("auto", "browser", "local")
DEFAULT_STT_LANGUAGE = "en-US"
MIN_TTS_RATE = 0.5
MAX_TTS_RATE = 2.0
DEFAULT_TTS_RATE = 1.0
_MAX_VOICE_NAME_LENGTH = 200
_LANGUAGE_RE = re.compile(r"^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$")


def _validated_rate(value: Any) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        return DEFAULT_TTS_RATE
    rate = float(value)
    if not math.isfinite(rate):
        return DEFAULT_TTS_RATE
    return round(min(MAX_TTS_RATE, max(MIN_TTS_RATE, rate)), 2)


def _validated_language(value: Any) -> str:
    if not isinstance(value, str):
        return DEFAULT_STT_LANGUAGE
    candidate = value.strip()
    if candidate and _LANGUAGE_RE.match(candidate) and len(candidate) <= 16:
        return candidate
    return DEFAULT_STT_LANGUAGE


def _validated_voice(value: Any) -> str:
    if not isinstance(value, str):
        return ""
    return value.strip()[:_MAX_VOICE_NAME_LENGTH]


@dataclass(frozen=True, slots=True)
class DesktopSettings:
    """Persisted desktop preferences."""

    width: int = DEFAULT_WIDTH
    height: int = DEFAULT_HEIGHT
    x: int | None = None
    y: int | None = None
    on_top: bool = False
    theme: str = "midnight"
    compact: bool = False
    voice_enabled: bool = True
    voice_consent: bool = False
    auto_speak: bool = False
    tts_muted: bool = False
    tts_rate: float = DEFAULT_TTS_RATE
    tts_voice: str = ""
    stt_language: str = DEFAULT_STT_LANGUAGE
    voice_input_engine: str = "auto"

    def with_validated_values(self) -> DesktopSettings:
        width = (
            self.width
            if isinstance(self.width, int)
            and not isinstance(self.width, bool)
            and MIN_WIDTH <= self.width <= MAX_WIDTH
            else DEFAULT_WIDTH
        )
        height = (
            self.height
            if isinstance(self.height, int)
            and not isinstance(self.height, bool)
            and MIN_HEIGHT <= self.height <= MAX_HEIGHT
            else DEFAULT_HEIGHT
        )
        x = self.x if isinstance(self.x, int) and not isinstance(self.x, bool) else None
        y = self.y if isinstance(self.y, int) and not isinstance(self.y, bool) else None
        engine = (
            self.voice_input_engine if self.voice_input_engine in VALID_VOICE_ENGINES else "auto"
        )
        return DesktopSettings(
            width=width,
            height=height,
            x=x,
            y=y,
            on_top=bool(self.on_top),
            theme=self.theme if self.theme in VALID_THEMES else "midnight",
            compact=bool(self.compact),
            voice_enabled=bool(self.voice_enabled),
            voice_consent=bool(self.voice_consent),
            auto_speak=bool(self.auto_speak),
            tts_muted=bool(self.tts_muted),
            tts_rate=_validated_rate(self.tts_rate),
            tts_voice=_validated_voice(self.tts_voice),
            stt_language=_validated_language(self.stt_language),
            voice_input_engine=engine,
        )


class DesktopSettingsStore:
    """Small tolerant JSON store under the L.A.R.P.Y. data directory."""

    def __init__(self, path: Path) -> None:
        self._path = Path(path).expanduser()

    @property
    def path(self) -> Path:
        return self._path

    def load(self) -> DesktopSettings:
        try:
            raw = self._path.read_text(encoding="utf-8")
        except (OSError, UnicodeError):
            return DesktopSettings()
        try:
            payload: Any = json.loads(raw)
        except (json.JSONDecodeError, RecursionError):
            return DesktopSettings()
        if not isinstance(payload, dict):
            return DesktopSettings()

        def _int_or_none(value: Any) -> int | None:
            if isinstance(value, bool) or not isinstance(value, int):
                return None
            return value

        def _bool_or(value: Any, default: bool) -> bool:
            return value if isinstance(value, bool) else default

        try:
            defaults = DesktopSettings()
            return DesktopSettings(
                width=int(payload.get("width", DEFAULT_WIDTH)),
                height=int(payload.get("height", DEFAULT_HEIGHT)),
                x=_int_or_none(payload.get("x")),
                y=_int_or_none(payload.get("y")),
                on_top=bool(payload.get("on_top", False)),
                theme=str(payload.get("theme", "midnight")),
                compact=_bool_or(payload.get("compact"), defaults.compact),
                voice_enabled=_bool_or(payload.get("voice_enabled"), defaults.voice_enabled),
                voice_consent=_bool_or(payload.get("voice_consent"), defaults.voice_consent),
                auto_speak=_bool_or(payload.get("auto_speak"), defaults.auto_speak),
                tts_muted=_bool_or(payload.get("tts_muted"), defaults.tts_muted),
                tts_rate=payload.get("tts_rate", defaults.tts_rate),
                tts_voice=payload.get("tts_voice", defaults.tts_voice),
                stt_language=payload.get("stt_language", defaults.stt_language),
                voice_input_engine=payload.get("voice_input_engine", defaults.voice_input_engine),
            ).with_validated_values()
        except (TypeError, ValueError):
            return DesktopSettings()

    def save(self, settings: DesktopSettings) -> None:
        validated = settings.with_validated_values()
        try:
            self._path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            temp_path = self._path.with_suffix(self._path.suffix + ".tmp")
            temp_path.write_text(
                json.dumps(asdict(validated), indent=2, sort_keys=True),
                encoding="utf-8",
            )
            if os.name == "posix":
                for candidate in (self._path, temp_path):
                    with contextlib.suppress(OSError):
                        candidate.chmod(0o600)
            temp_path.replace(self._path)
        except OSError:
            # Preferences are non-critical; failing to save must not break the app.
            pass
