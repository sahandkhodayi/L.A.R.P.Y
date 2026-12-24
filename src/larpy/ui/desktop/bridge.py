"""Thin pywebview bridge exposing the runtime to the local frontend."""

from __future__ import annotations

import contextlib
import json
import math
from typing import Any

from larpy.errors import DesktopError, InvalidInputError
from larpy.ui.desktop.controller import DesktopRuntime
from larpy.ui.desktop.settings_store import (
    COMPACT_HEIGHT,
    COMPACT_WIDTH,
    MAX_TTS_RATE,
    MIN_TTS_RATE,
    VALID_THEMES,
    VALID_VOICE_ENGINES,
    DesktopSettings,
    DesktopSettingsStore,
)


class DesktopBridge:
    """JS API object passed to pywebview. All methods are callable from JS."""

    def __init__(
        self,
        runtime: DesktopRuntime,
        settings_store: DesktopSettingsStore,
        *,
        environment: Any | None = None,
    ) -> None:
        self._runtime = runtime
        self._settings_store = settings_store
        self._environment = environment
        self._window: Any | None = None
        self._preferences = settings_store.load()
        self._hotkey_active = False
        self._hotkey_error: str | None = None
        runtime.set_emit(self._push_event)

    def _attach_window(self, window: Any) -> None:
        self._window = window
        self._apply_on_top(self._preferences.on_top)

    def _push_event(self, event: dict[str, Any]) -> None:
        window = self._window
        if window is None:
            return
        payload = (
            json.dumps(event, ensure_ascii=False, separators=(",", ":"))
            .replace("\u2028", "\\u2028")
            .replace("\u2029", "\\u2029")
        )
        script = (
            "window.LarpyDesktop && window.LarpyDesktop.onEvent ? "
            f"window.LarpyDesktop.onEvent({payload}) : undefined"
        )
        with contextlib.suppress(Exception):
            # The window may be closing or reloading; events are safe to drop.
            window.evaluate_js(script)

    def _apply_on_top(self, on_top: bool) -> None:
        window = self._window
        if window is None:
            return
        with contextlib.suppress(Exception):
            window.on_top = bool(on_top)

    def _require_window(self) -> Any:
        window = self._window
        if window is None:
            raise DesktopError("The desktop window is not available.")
        return window

    # ------------------------------------------------------------------
    # Chat / conversation API
    # ------------------------------------------------------------------

    def bootstrap(self) -> dict[str, Any]:
        payload = self._runtime.bootstrap()
        payload["ui"] = self._preferences_payload()
        if self._environment is not None and hasattr(self._environment, "to_dict"):
            payload["platform"] = self._environment.to_dict()
        return payload

    def new_conversation(self) -> dict[str, Any]:
        return self._runtime.new_conversation()

    def load_conversation(self, conversation_id: Any) -> dict[str, Any]:
        return self._runtime.load_conversation(conversation_id)

    def rename_conversation(self, conversation_id: Any, title: Any) -> dict[str, Any]:
        return self._runtime.rename_conversation(conversation_id, title)

    def delete_conversation(self, conversation_id: Any) -> dict[str, Any]:
        return self._runtime.delete_conversation(conversation_id)

    def search_conversations(self, query: Any) -> dict[str, Any]:
        return self._runtime.search_conversations(query)

    def test_connection(self) -> dict[str, Any]:
        return self._runtime.test_connection()

    def list_models(self) -> dict[str, Any]:
        return self._runtime.list_models()

    def set_model(self, model: Any) -> dict[str, Any]:
        return self._runtime.set_model(model)

    def send_message(self, text: Any) -> dict[str, Any]:
        return self._runtime.start_turn(text)

    def cancel_generation(self) -> dict[str, Any]:
        return self._runtime.cancel_turn()

    def open_external(self, url: Any) -> dict[str, Any]:
        return self._runtime.open_external(url)

    # ------------------------------------------------------------------
    # Voice input / output
    # ------------------------------------------------------------------

    def voice_status(self) -> dict[str, Any]:
        return self._runtime.voice_status()

    def voice_transcribe(
        self, data_url: Any, mime_type: Any = None, language: Any = None
    ) -> dict[str, Any]:
        return self._runtime.transcribe_audio(data_url, mime_type, language)

    # ------------------------------------------------------------------
    # Reader API
    # ------------------------------------------------------------------

    def reader_state(self) -> dict[str, Any]:
        return self._runtime.reader_state()

    def reader_capture_page(self, prefer_region: Any = True) -> dict[str, Any]:
        return self._runtime.capture_page(prefer_region)

    def reader_capture_fullscreen(self) -> dict[str, Any]:
        return self._runtime.capture_fullscreen()

    def reader_import_image_file(self) -> dict[str, Any]:
        window = self._require_window()
        dialog_type: Any
        try:
            import webview

            dialog_type = webview.FileDialog.OPEN
        except Exception:
            dialog_type = 10  # pywebview OPEN_DIALOG fallback
        try:
            selected = window.create_file_dialog(
                dialog_type,
                allow_multiple=False,
                file_types=("Images (*.png;*.jpg;*.jpeg;*.webp;*.bmp)",),
            )
        except Exception as exc:
            raise DesktopError(f"Could not open the image picker: {type(exc).__name__}") from exc
        if not selected:
            return {"cancelled": True, "extraction": None}
        path = selected[0] if isinstance(selected, (list, tuple)) else str(selected)
        if not isinstance(path, str) or not path:
            return {"cancelled": True, "extraction": None}
        return self._runtime.import_image_path(path)

    def reader_import_image_data_url(
        self, data_url: Any, filename: Any = None, source_kind: Any = "image_file"
    ) -> dict[str, Any]:
        return self._runtime.import_image_data_url(data_url, filename, source_kind)

    def reader_run_ocr(self, extraction_id: Any) -> dict[str, Any]:
        return self._runtime.run_ocr(extraction_id)

    def reader_update_markdown(self, extraction_id: Any, markdown: Any) -> dict[str, Any]:
        return self._runtime.update_extraction_markdown(extraction_id, markdown)

    def reader_save_extraction(self, extraction_id: Any, markdown: Any = None) -> dict[str, Any]:
        return self._runtime.save_extraction(extraction_id, markdown)

    def reader_get_extraction(self, extraction_id: Any) -> dict[str, Any]:
        return self._runtime.get_extraction(extraction_id)

    def reader_list_extractions(self) -> dict[str, Any]:
        return self._runtime.list_extractions()

    def reader_delete_extraction(self, extraction_id: Any) -> dict[str, Any]:
        return self._runtime.delete_extraction(extraction_id)

    def reader_send_extraction(
        self, extraction_id: Any, mode: Any = "explain", question: Any = None
    ) -> dict[str, Any]:
        return self._runtime.send_extraction(extraction_id, mode, question)

    # ------------------------------------------------------------------
    # Preferences / window controls
    # ------------------------------------------------------------------

    def _preferences_payload(self) -> dict[str, Any]:
        return {
            "theme": self._preferences.theme,
            "always_on_top": self._preferences.on_top,
            "hotkey": self._runtime.info.hotkey,
            "themes": list(VALID_THEMES),
            "hotkey_active": self._hotkey_active,
            "hotkey_error": self._hotkey_error,
            "compact": self._preferences.compact,
            "voice_enabled": self._preferences.voice_enabled,
            "voice_consent": self._preferences.voice_consent,
            "auto_speak": self._preferences.auto_speak,
            "tts_muted": self._preferences.tts_muted,
            "tts_rate": self._preferences.tts_rate,
            "tts_voice": self._preferences.tts_voice,
            "stt_language": self._preferences.stt_language,
            "voice_input_engine": self._preferences.voice_input_engine,
        }

    def _set_hotkey_status(self, active: bool, error: str | None = None) -> None:
        self._hotkey_active = active
        self._hotkey_error = error

    def _save_window_geometry(self, width: int, height: int, x: int, y: int) -> None:
        current = self._preferences
        if current.compact:
            # Preserve the expanded workspace geometry while in compact companion mode.
            return
        updated = DesktopSettings(
            width=width,
            height=height,
            x=x,
            y=y,
            on_top=current.on_top,
            theme=current.theme,
            compact=current.compact,
            voice_enabled=current.voice_enabled,
            voice_consent=current.voice_consent,
            auto_speak=current.auto_speak,
            tts_muted=current.tts_muted,
            tts_rate=current.tts_rate,
            tts_voice=current.tts_voice,
            stt_language=current.stt_language,
            voice_input_engine=current.voice_input_engine,
        ).with_validated_values()
        self._preferences = updated
        self._settings_store.save(updated)

    def _preference_updates(self, updates: dict[str, Any]) -> DesktopSettings:
        current = self._preferences

        def _boolean(name: str, current_value: bool) -> bool:
            if name not in updates:
                return current_value
            value = updates[name]
            if not isinstance(value, bool):
                raise InvalidInputError(f"{name} must be true or false.")
            return value

        theme = updates.get("theme", current.theme)
        if not isinstance(theme, str) or theme not in VALID_THEMES:
            raise InvalidInputError("Unknown theme.")
        always_on_top = _boolean("always_on_top", current.on_top)
        voice_enabled = _boolean("voice_enabled", current.voice_enabled)
        voice_consent = _boolean("voice_consent", current.voice_consent)
        auto_speak = _boolean("auto_speak", current.auto_speak)
        tts_muted = _boolean("tts_muted", current.tts_muted)

        tts_rate = current.tts_rate
        if "tts_rate" in updates:
            raw_rate = updates["tts_rate"]
            if isinstance(raw_rate, bool) or not isinstance(raw_rate, int | float):
                raise InvalidInputError("tts_rate must be a number.")
            candidate = float(raw_rate)
            if not math.isfinite(candidate) or not MIN_TTS_RATE <= candidate <= MAX_TTS_RATE:
                raise InvalidInputError(
                    f"tts_rate must be between {MIN_TTS_RATE:g} and {MAX_TTS_RATE:g}."
                )
            tts_rate = candidate

        tts_voice = current.tts_voice
        if "tts_voice" in updates:
            raw_voice = updates["tts_voice"]
            if not isinstance(raw_voice, str) or len(raw_voice) > 200:
                raise InvalidInputError("tts_voice must be a short text value.")
            tts_voice = raw_voice

        stt_language = current.stt_language
        if "stt_language" in updates:
            raw_language = updates["stt_language"]
            if not isinstance(raw_language, str) or len(raw_language) > 16:
                raise InvalidInputError("stt_language must be a short language code.")
            stt_language = raw_language

        engine = current.voice_input_engine
        if "voice_input_engine" in updates:
            raw_engine = updates["voice_input_engine"]
            if not isinstance(raw_engine, str) or raw_engine not in VALID_VOICE_ENGINES:
                raise InvalidInputError("Unknown voice input engine.")
            engine = raw_engine

        return DesktopSettings(
            width=current.width,
            height=current.height,
            x=current.x,
            y=current.y,
            on_top=always_on_top,
            theme=theme,
            compact=current.compact,
            voice_enabled=voice_enabled,
            voice_consent=voice_consent,
            auto_speak=auto_speak,
            tts_muted=tts_muted,
            tts_rate=tts_rate,
            tts_voice=tts_voice,
            stt_language=stt_language,
            voice_input_engine=engine,
        ).with_validated_values()

    def save_preferences(self, updates: Any) -> dict[str, Any]:
        if not isinstance(updates, dict):
            raise InvalidInputError("Preferences payload must be an object.")
        updated = self._preference_updates(updates)
        self._preferences = updated
        self._settings_store.save(updated)
        self._apply_on_top(updated.on_top)
        return self._preferences_payload()

    def window_set_compact(self, compact: Any) -> dict[str, Any]:
        if not isinstance(compact, bool):
            raise InvalidInputError("compact must be true or false.")
        current = self._preferences
        if compact == current.compact:
            return self._preferences_payload()
        updated = DesktopSettings(
            width=current.width,
            height=current.height,
            x=current.x,
            y=current.y,
            on_top=current.on_top,
            theme=current.theme,
            compact=compact,
            voice_enabled=current.voice_enabled,
            voice_consent=current.voice_consent,
            auto_speak=current.auto_speak,
            tts_muted=current.tts_muted,
            tts_rate=current.tts_rate,
            tts_voice=current.tts_voice,
            stt_language=current.stt_language,
            voice_input_engine=current.voice_input_engine,
        ).with_validated_values()
        self._preferences = updated
        self._settings_store.save(updated)
        window = self._window
        if window is not None:
            resize = getattr(window, "resize", None)
            if callable(resize):
                target_w, target_h = (
                    (COMPACT_WIDTH, COMPACT_HEIGHT) if compact else (updated.width, updated.height)
                )
                with contextlib.suppress(Exception):
                    resize(target_w, target_h)
        return self._preferences_payload()

    def window_minimize(self) -> dict[str, Any]:
        self._require_window().minimize()
        return {"ok": True}

    def window_close(self) -> dict[str, Any]:
        self._require_window().destroy()
        return {"ok": True}

    def window_toggle_on_top(self) -> dict[str, Any]:
        current = self._preferences
        updated = DesktopSettings(
            width=current.width,
            height=current.height,
            x=current.x,
            y=current.y,
            on_top=not current.on_top,
            theme=current.theme,
            compact=current.compact,
            voice_enabled=current.voice_enabled,
            voice_consent=current.voice_consent,
            auto_speak=current.auto_speak,
            tts_muted=current.tts_muted,
            tts_rate=current.tts_rate,
            tts_voice=current.tts_voice,
            stt_language=current.stt_language,
            voice_input_engine=current.voice_input_engine,
        )
        self._preferences = updated
        self._settings_store.save(updated)
        self._apply_on_top(updated.on_top)
        return self._preferences_payload()
