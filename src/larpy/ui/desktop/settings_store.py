"""Local desktop window/UI preferences (never stores API keys)."""

from __future__ import annotations

import contextlib
import json
import os
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

DEFAULT_WIDTH = 700
DEFAULT_HEIGHT = 520
MIN_WIDTH = 520
MAX_WIDTH = 2200
MIN_HEIGHT = 380
MAX_HEIGHT = 1600
VALID_THEMES = ("midnight", "phosphor", "amber")


@dataclass(frozen=True, slots=True)
class DesktopSettings:
    """Persisted desktop preferences."""

    width: int = DEFAULT_WIDTH
    height: int = DEFAULT_HEIGHT
    x: int | None = None
    y: int | None = None
    on_top: bool = False
    theme: str = "midnight"

    def with_validated_values(self) -> DesktopSettings:
        width = self.width if MIN_WIDTH <= self.width <= MAX_WIDTH else DEFAULT_WIDTH
        height = self.height if MIN_HEIGHT <= self.height <= MAX_HEIGHT else DEFAULT_HEIGHT
        theme = self.theme if self.theme in VALID_THEMES else "midnight"
        return DesktopSettings(
            width=width,
            height=height,
            x=self.x,
            y=self.y,
            on_top=bool(self.on_top),
            theme=theme,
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

        try:
            return DesktopSettings(
                width=int(payload.get("width", DEFAULT_WIDTH)),
                height=int(payload.get("height", DEFAULT_HEIGHT)),
                x=_int_or_none(payload.get("x")),
                y=_int_or_none(payload.get("y")),
                on_top=bool(payload.get("on_top", False)),
                theme=str(payload.get("theme", "midnight")),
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
