"""UI-agnostic desktop backend controller.

The desktop window (pywebview) runs its GUI on the main thread, while the
provider client and SQLite connection stay on a dedicated asyncio event-loop
thread. This keeps the sync SQLite connection single-threaded (required by
``sqlite3``) and prevents blocking the window while streaming.
"""

from __future__ import annotations

import asyncio
import concurrent.futures
import contextlib
import threading
import webbrowser
from collections.abc import Callable, Coroutine
from dataclasses import dataclass
from typing import Any, TypeVar
from urllib.parse import urlsplit

from larpy import __version__
from larpy.conversation.service import ConversationService
from larpy.errors import DesktopError, InvalidInputError, LarpyError
from larpy.ui.viewmodels import ConversationView, MessageView

T = TypeVar("T")

EventCallback = Callable[[dict[str, Any]], None]
CloseStore = Callable[[], None]
ServiceFactory = Callable[[], tuple[ConversationService, CloseStore]]

_HISTORY_LIMIT = 200
_MAX_EXTERNAL_URL_LENGTH = 2048


@dataclass(frozen=True, slots=True)
class RuntimeInfo:
    """Non-secret runtime metadata exposed to the desktop UI."""

    provider: str
    base_url: str
    model: str
    request_timeout: float
    db_path: str
    hotkey: str
    system_prompt_enabled: bool
    app_version: str = __version__

    def to_dict(self) -> dict[str, Any]:
        return {
            "provider": self.provider,
            "base_url": self.base_url,
            "model": self.model,
            "request_timeout": self.request_timeout,
            "db_path": self.db_path,
            "hotkey": self.hotkey,
            "system_prompt_enabled": self.system_prompt_enabled,
            "app_version": self.app_version,
        }


def _coerce_conversation_id(value: Any) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        raise InvalidInputError("Conversation id must be an integer.")
    return value


class DesktopRuntime:
    """Thread-safe facade over ``ConversationService`` for the desktop shell.

    All service/store calls execute on a dedicated event-loop thread that owns
    the SQLite connection and provider client. Public methods may be called
    from any thread.
    """

    def __init__(
        self,
        *,
        service_factory: ServiceFactory,
        info: RuntimeInfo,
        emit: EventCallback | None = None,
        emit_interval: float = 0.033,
    ) -> None:
        self._service_factory = service_factory
        self._info = info
        self._emit_callback = emit
        self._emit_interval = max(0.0, emit_interval)
        self._thread: threading.Thread | None = None
        self._loop: asyncio.AbstractEventLoop | None = None
        self._service: ConversationService | None = None
        self._close_store: CloseStore | None = None
        self._active_task: asyncio.Task[None] | None = None
        self._turn_counter = 0
        self._startup_error: str | None = None
        self._startup_exception: BaseException | None = None
        self._ready = threading.Event()
        self._started = False
        self._closed = False
        self._shutdown_done = False
        self._state_lock = threading.Lock()

    @property
    def info(self) -> RuntimeInfo:
        return self._info

    def set_emit(self, emit: EventCallback | None) -> None:
        self._emit_callback = emit

    def start(self) -> None:
        """Start the backend event-loop thread and wait until it is ready."""
        with self._state_lock:
            if self._started:
                return
            self._started = True
        self._thread = threading.Thread(
            target=self._thread_main, name="larpy-desktop-backend", daemon=True
        )
        self._thread.start()
        if not self._ready.wait(timeout=30.0):
            raise DesktopError("Timed out while starting the L.A.R.P.Y. backend.")
        if self._startup_exception is not None:
            raise self._startup_exception
        if self._service is None:
            raise DesktopError("The L.A.R.P.Y. backend failed to start.")

    def shutdown(self) -> None:
        """Cancel any active turn, close provider/store resources, and stop the loop."""
        with self._state_lock:
            if self._shutdown_done:
                return
            self._shutdown_done = True
        loop = self._loop
        thread = self._thread
        if loop is not None and loop.is_running():
            try:
                future = asyncio.run_coroutine_threadsafe(self._shutdown_async(), loop)
                future.result(timeout=15.0)
            except Exception:
                pass
            with contextlib.suppress(RuntimeError):
                loop.call_soon_threadsafe(loop.stop)
        if thread is not None and thread is not threading.current_thread():
            thread.join(timeout=5.0)

    def _thread_main(self) -> None:
        loop = asyncio.new_event_loop()
        asyncio.set_event_loop(loop)
        self._loop = loop
        service: ConversationService | None = None
        try:
            service, self._close_store = self._service_factory()
            self._service = service
            try:
                service.resume_latest()
            except LarpyError as exc:
                self._startup_error = str(exc)
            self._ready.set()
            loop.run_forever()
        except BaseException as exc:  # noqa: BLE001 - propagated to start()
            self._startup_exception = exc
            self._ready.set()
        finally:
            if service is not None and not self._shutdown_done:
                with contextlib.suppress(Exception):
                    loop.run_until_complete(service.aclose())
            if self._close_store is not None:
                with contextlib.suppress(Exception):
                    self._close_store()
            with contextlib.suppress(Exception):
                loop.run_until_complete(loop.shutdown_asyncgens())
            loop.close()

    async def _shutdown_async(self) -> None:
        task = self._active_task
        if task is not None and not task.done():
            task.cancel()
            with contextlib.suppress(Exception):
                await task
        self._active_task = None
        service = self._service
        if service is not None:
            await service.aclose()
        self._closed = True

    def _emit(self, event: dict[str, Any]) -> None:
        callback = self._emit_callback
        if callback is None:
            return
        with contextlib.suppress(Exception):
            # Never let a broken UI callback abort the streaming turn.
            callback(event)

    def _call(self, coroutine: Coroutine[Any, Any, T]) -> T:
        loop = self._loop
        if self._closed or loop is None or not loop.is_running():
            coroutine.close()
            raise DesktopError("The desktop backend is not running.")
        future = asyncio.run_coroutine_threadsafe(coroutine, loop)
        try:
            return future.result(timeout=30.0)
        except concurrent.futures.TimeoutError as exc:
            future.cancel()
            raise DesktopError("The desktop backend did not respond in time.") from exc

    def _require_service(self) -> ConversationService:
        service = self._service
        if service is None:
            raise DesktopError("The desktop backend is not ready.")
        return service

    def _capabilities_dict(self, service: ConversationService) -> dict[str, bool]:
        capabilities = service.capabilities
        return {
            "supports_streaming": capabilities.supports_streaming,
            "supports_vision": capabilities.supports_vision,
            "supports_reasoning": capabilities.supports_reasoning,
        }

    def _conversation_meta(self) -> dict[str, Any]:
        service = self._require_service()
        active = service.conversation
        summaries = service.history(limit=_HISTORY_LIMIT)
        active_payload: dict[str, Any] | None = None
        if active is not None:
            active_summary = next(
                (summary for summary in summaries if summary.conversation.id == active.id),
                None,
            )
            active_payload = (
                ConversationView.from_summary(active_summary).to_dict()
                if active_summary is not None
                else ConversationView.from_conversation(active).to_dict()
            )
        return {
            "conversations": [
                ConversationView.from_summary(summary).to_dict() for summary in summaries
            ],
            "active_conversation": active_payload,
        }

    def _state_payload(self, *, include_messages: bool = True) -> dict[str, Any]:
        service = self._require_service()
        payload: dict[str, Any] = {
            "model": service.model,
            "capabilities": self._capabilities_dict(service),
            "streaming": self._is_streaming_locked(),
            **self._conversation_meta(),
        }
        if include_messages:
            payload["messages"] = [
                MessageView.from_stored(record).to_dict() for record in service.message_records
            ]
        return payload

    def _is_streaming_locked(self) -> bool:
        task = self._active_task
        if task is not None and not task.done():
            return True
        service = self._service
        return bool(service is not None and service.is_streaming)

    # ------------------------------------------------------------------
    # Public API (safe to call from UI/JS threads)
    # ------------------------------------------------------------------

    def bootstrap(self) -> dict[str, Any]:
        return self._call(self._bootstrap())

    async def _bootstrap(self) -> dict[str, Any]:
        service = self._require_service()
        payload: dict[str, Any] = {
            "app": {"name": "L.A.R.P.Y.", "version": __version__},
            "settings": self._info.to_dict(),
            "startup_error": self._startup_error,
            **self._state_payload(),
        }
        payload["capabilities"] = self._capabilities_dict(service)
        return payload

    def new_conversation(self) -> dict[str, Any]:
        return self._call(self._new_conversation())

    async def _new_conversation(self) -> dict[str, Any]:
        self._require_service().start_new()
        return self._state_payload()

    def load_conversation(self, conversation_id: Any) -> dict[str, Any]:
        conversation = _coerce_conversation_id(conversation_id)
        return self._call(self._load_conversation(conversation))

    async def _load_conversation(self, conversation_id: int) -> dict[str, Any]:
        self._require_service().load_conversation(conversation_id)
        return self._state_payload()

    def rename_conversation(self, conversation_id: Any, title: Any) -> dict[str, Any]:
        conversation = _coerce_conversation_id(conversation_id)
        if not isinstance(title, str):
            raise InvalidInputError("Conversation title must be text.")
        return self._call(self._rename_conversation(conversation, title))

    async def _rename_conversation(self, conversation_id: int, title: str) -> dict[str, Any]:
        self._require_service().rename_conversation(conversation_id, title)
        return self._state_payload(include_messages=False)

    def delete_conversation(self, conversation_id: Any) -> dict[str, Any]:
        conversation = _coerce_conversation_id(conversation_id)
        return self._call(self._delete_conversation(conversation))

    async def _delete_conversation(self, conversation_id: int) -> dict[str, Any]:
        self._require_service().delete_conversation(conversation_id)
        return self._state_payload()

    def set_model(self, model: Any) -> dict[str, Any]:
        if not isinstance(model, str):
            raise InvalidInputError("Model id must be text.")
        return self._call(self._set_model(model))

    async def _set_model(self, model: str) -> dict[str, Any]:
        service = self._require_service()
        selected = service.set_model(model)
        return {"model": selected, "capabilities": self._capabilities_dict(service)}

    def start_turn(self, text: Any) -> dict[str, Any]:
        if not isinstance(text, str):
            raise InvalidInputError("Message must be text.")
        stripped = text.strip()
        if not stripped:
            raise InvalidInputError("Message cannot be empty.")
        return self._call(self._start_turn(stripped))

    async def _start_turn(self, text: str) -> dict[str, Any]:
        service = self._require_service()
        if self._active_task is not None and not self._active_task.done():
            raise InvalidInputError("A reply is already being generated.")
        if service.is_streaming:
            raise InvalidInputError("A reply is already being generated.")
        self._turn_counter += 1
        turn_id = f"turn-{self._turn_counter}"
        self._active_task = asyncio.create_task(self._run_turn(text, turn_id))
        return {"turn_id": turn_id}

    def cancel_turn(self) -> dict[str, Any]:
        return self._call(self._cancel_turn())

    async def _cancel_turn(self) -> dict[str, Any]:
        task = self._active_task
        if task is None or task.done():
            return {"cancelled": False}
        task.cancel()
        return {"cancelled": True}

    async def _run_turn(self, text: str, turn_id: str) -> None:
        service = self._require_service()
        loop = asyncio.get_running_loop()
        pending: list[str] = []
        had_text = False
        last_flush = loop.time()
        self._emit({"type": "turn_started", "turn_id": turn_id})

        def flush() -> None:
            nonlocal last_flush
            if not pending:
                last_flush = loop.time()
                return
            chunk = "".join(pending)
            pending.clear()
            last_flush = loop.time()
            self._emit({"type": "text_delta", "turn_id": turn_id, "text": chunk})

        try:
            async for delta in service.stream_reply(text):
                if not delta:
                    continue
                had_text = True
                pending.append(delta)
                if loop.time() - last_flush >= self._emit_interval:
                    flush()
            flush()
        except asyncio.CancelledError:
            flush()
            self._emit(
                {
                    "type": "turn_cancelled",
                    "turn_id": turn_id,
                    "partial": had_text,
                    **self._state_payload(include_messages=False),
                    "streaming": False,
                }
            )
        except LarpyError as exc:
            flush()
            self._emit(
                {
                    "type": "turn_error",
                    "turn_id": turn_id,
                    "message": str(exc),
                    "partial": had_text,
                    **self._state_payload(include_messages=False),
                    "streaming": False,
                }
            )
        except Exception as exc:  # noqa: BLE001 - unexpected errors must be shown safely
            flush()
            self._emit(
                {
                    "type": "turn_error",
                    "turn_id": turn_id,
                    "message": f"Unexpected error while generating a reply ({type(exc).__name__}).",
                    "partial": had_text,
                    **self._state_payload(include_messages=False),
                    "streaming": False,
                }
            )
        else:
            flush()
            snapshot = self._state_payload()
            snapshot["streaming"] = False
            self._emit({"type": "turn_complete", "turn_id": turn_id, **snapshot})
        finally:
            if self._active_task is asyncio.current_task():
                self._active_task = None

    def open_external(self, url: Any) -> dict[str, Any]:
        if not isinstance(url, str):
            raise InvalidInputError("URL must be text.")
        candidate = url.strip()
        if not candidate or len(candidate) > _MAX_EXTERNAL_URL_LENGTH:
            raise InvalidInputError("URL is not valid.")
        if any(ord(ch) < 32 or ord(ch) == 127 or ch.isspace() for ch in candidate):
            raise InvalidInputError("URL is not valid.")
        try:
            parts = urlsplit(candidate)
        except ValueError as exc:
            raise InvalidInputError("URL is not valid.") from exc
        if parts.scheme not in ("http", "https") or not parts.netloc:
            raise InvalidInputError("Only http:// and https:// links can be opened.")
        if parts.username is not None or parts.password is not None:
            raise InvalidInputError("URLs with embedded credentials are not allowed.")
        opened = webbrowser.open(candidate)
        return {"opened": bool(opened)}
