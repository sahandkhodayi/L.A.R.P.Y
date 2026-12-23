"""Thin pywebview bridge exposing the runtime to the local frontend."""

from __future__ import annotations

import contextlib
import json
from typing import Any

from larpy.errors import DesktopError, InvalidInputError
from larpy.ui.desktop.controller import DesktopRuntime
from larpy.ui.desktop.settings_store import (
    VALID_THEMES,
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
        }

    def _set_hotkey_status(self, active: bool, error: str | None = None) -> None:
        self._hotkey_active = active
        self._hotkey_error = error

    def _save_window_geometry(self, width: int, height: int, x: int, y: int) -> None:
        current = self._preferences
        updated = DesktopSettings(
            width=width,
            height=height,
            x=x,
            y=y,
            on_top=current.on_top,
            theme=current.theme,
        ).with_validated_values()
        self._preferences = updated
        self._settings_store.save(updated)

    def save_preferences(self, updates: Any) -> dict[str, Any]:
        if not isinstance(updates, dict):
            raise InvalidInputError("Preferences payload must be an object.")
        current = self._preferences
        theme = updates.get("theme", current.theme)
        always_on_top = updates.get("always_on_top", current.on_top)
        if not isinstance(theme, str) or theme not in VALID_THEMES:
            raise InvalidInputError("Unknown theme.")
        if not isinstance(always_on_top, bool):
            raise InvalidInputError("always_on_top must be true or false.")
        updated = DesktopSettings(
            width=current.width,
            height=current.height,
            x=current.x,
            y=current.y,
            on_top=always_on_top,
            theme=theme,
        )
        self._preferences = updated
        self._settings_store.save(updated)
        self._apply_on_top(always_on_top)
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
        )
        self._preferences = updated
        self._settings_store.save(updated)
        self._apply_on_top(updated.on_top)
        return self._preferences_payload()
