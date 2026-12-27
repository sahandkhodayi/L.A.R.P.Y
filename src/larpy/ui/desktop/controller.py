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
from larpy.errors import DesktopError, InvalidInputError, LarpyError, ProviderResponseError
from larpy.extraction.preview import normalize_reader_mode
from larpy.models import MessageSource
from larpy.reader import ReaderService
from larpy.speech import (
    LocalWhisperTranscriber,
    SpeechStatus,
    decode_audio_payload,
)
from larpy.ui.viewmodels import ConversationView, MessageView

T = TypeVar("T")

EventCallback = Callable[[dict[str, Any]], None]
CloseStore = Callable[[], None]
ServiceFactory = Callable[[], tuple[ConversationService, CloseStore]]
ReaderFactory = Callable[[ConversationService], ReaderService]
Transcriber = LocalWhisperTranscriber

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
    credentials_configured: bool = True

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
            "credentials_configured": self.credentials_configured,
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
        reader_factory: ReaderFactory | None = None,
        transcriber: Transcriber | None = None,
    ) -> None:
        self._service_factory = service_factory
        self._info = info
        self._emit_callback = emit
        self._emit_interval = max(0.0, emit_interval)
        self._thread: threading.Thread | None = None
        self._loop: asyncio.AbstractEventLoop | None = None
        self._service: ConversationService | None = None
        self._reader_factory = reader_factory
        self._reader: ReaderService | None = None
        self._transcriber = transcriber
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
            if self._reader_factory is not None:
                self._reader = self._reader_factory(service)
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
            # OCR workers are bounded/cancellable child processes on Linux.
            # Drain asyncio's default executor before closing the loop so a
            # cancelled to_thread future cannot call back into a closed loop.
            with contextlib.suppress(Exception):
                loop.run_until_complete(loop.shutdown_default_executor())
            loop.close()

    async def _shutdown_async(self) -> None:
        task = self._active_task
        if task is not None and not task.done():
            task.cancel()
            with contextlib.suppress(asyncio.CancelledError, Exception):
                await task
        self._active_task = None
        reader = self._reader
        if reader is not None:
            with contextlib.suppress(Exception):
                reader.cleanup_temp()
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

    def _call(self, coroutine: Coroutine[Any, Any, T], *, timeout: float = 30.0) -> T:
        loop = self._loop
        if self._closed or loop is None or not loop.is_running():
            coroutine.close()
            raise DesktopError("The desktop backend is not running.")
        future = asyncio.run_coroutine_threadsafe(coroutine, loop)
        try:
            return future.result(timeout=timeout)
        except concurrent.futures.TimeoutError as exc:
            future.cancel()
            raise DesktopError("The desktop backend did not respond in time.") from exc

    def _require_service(self) -> ConversationService:
        service = self._service
        if service is None:
            raise DesktopError("The desktop backend is not ready.")
        return service

    def _require_reader(self) -> ReaderService:
        reader = self._reader
        if reader is None:
            raise DesktopError("The Reader backend is not available.")
        return reader

    def _reader_state_payload(self) -> dict[str, Any]:
        reader = self._reader
        if reader is None:
            return {
                "capture": None,
                "ocr": {
                    "available": False,
                    "engine": None,
                    "version": None,
                    "reason": "The Reader backend is not available.",
                },
                "extractions": [],
            }
        return reader.state()

    def _voice_status_payload(self) -> dict[str, Any]:
        transcriber = self._transcriber
        if transcriber is None:
            return SpeechStatus(
                available=False,
                engine=None,
                model=None,
                local=True,
                reason="Local speech recognition is not configured in this runtime.",
                install_hint=None,
            ).to_dict()
        return transcriber.status().to_dict()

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
            message_views: list[dict[str, Any]] = []
            for record in service.message_records:
                message_view = MessageView.from_stored(record).to_dict()
                if (
                    record.source is not None
                    and record.source.kind == "image"
                    and record.source.extraction_id is not None
                    and self._reader is not None
                ):
                    try:
                        extraction = self._reader.get_extraction(record.source.extraction_id)
                    except LarpyError:
                        extraction = {}
                    image_data_url = extraction.get("image_data_url")
                    if isinstance(image_data_url, str):
                        message_view["image_data_url"] = image_data_url
                message_views.append(message_view)
            payload["messages"] = message_views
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
            "reader": self._reader_state_payload(),
            "voice": self._voice_status_payload(),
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

    def search_conversations(self, query: Any) -> dict[str, Any]:
        if not isinstance(query, str):
            raise InvalidInputError("Search query must be text.")
        if len(query) > 200:
            raise InvalidInputError("Search query is too long.")
        return self._call(self._search_conversations(query.strip()))

    async def _search_conversations(self, query: str) -> dict[str, Any]:
        service = self._require_service()
        summaries = service.search_history(query, limit=100)
        return {
            "conversations": [
                ConversationView.from_summary(summary).to_dict() for summary in summaries
            ]
        }

    def test_connection(self) -> dict[str, Any]:
        """Run a real minimal provider completion against the active model."""
        return self._call(self._test_connection(), timeout=90.0)

    async def _test_connection(self) -> dict[str, Any]:
        result = await self._require_service().test_connection()
        return result.to_dict()

    def list_models(self) -> dict[str, Any]:
        return self._call(self._list_models(), timeout=60.0)

    async def _list_models(self) -> dict[str, Any]:
        service = self._require_service()
        models = await service.list_models()
        return {"models": models, "model": service.model}

    def start_turn(self, text: Any) -> dict[str, Any]:
        if not isinstance(text, str):
            raise InvalidInputError("Message must be text.")
        stripped = text.strip()
        if not stripped:
            raise InvalidInputError("Message cannot be empty.")
        return self._call(self._start_turn(stripped, source=None))

    def start_image_turn(self, text: Any, extraction_id: Any) -> dict[str, Any]:
        """Send a user prompt with the original captured image as one multimodal turn."""
        if not isinstance(text, str) or not text.strip():
            raise InvalidInputError("Message cannot be empty.")
        if isinstance(extraction_id, bool) or not isinstance(extraction_id, int):
            raise InvalidInputError("Screenshot attachment is not valid.")
        return self._call(self._start_image_turn(text.strip(), extraction_id), timeout=120.0)

    async def _start_image_turn(self, text: str, extraction_id: int) -> dict[str, Any]:
        reader = self._require_reader()
        # Persist the original file before any network request so retries and
        # conversation history never depend on a temporary capture path.
        record = reader.prepare_image_for_chat(extraction_id)
        service = self._require_service()
        if not service.capabilities.supports_vision:
            raise ProviderResponseError(
                "No image-capable model is configured. Add "
                "LARPY_VISION_PROVIDER=openai_compatible and LARPY_VISION_MODEL=<vision-model> "
                "to your L.A.R.P.Y. environment, restart the app, and retry. "
                "The screenshot has been saved locally."
            )
        source = MessageSource(
            kind="image",
            label=record.source_label,
            extraction_id=record.id,
        )
        return await self._start_turn(text, source=source)

    async def _start_turn(
        self, text: str, *, source: MessageSource | None = None
    ) -> dict[str, Any]:
        service = self._require_service()
        if self._active_task is not None and not self._active_task.done():
            raise InvalidInputError("A reply is already being generated.")
        if service.is_streaming:
            raise InvalidInputError("A reply is already being generated.")
        self._turn_counter += 1
        turn_id = f"turn-{self._turn_counter}"
        self._active_task = asyncio.create_task(self._run_turn(text, turn_id, source=source))
        return {"turn_id": turn_id}

    # ------------------------------------------------------------------
    # Voice input (optional local CPU transcription; never uploaded)
    # ------------------------------------------------------------------

    def voice_status(self) -> dict[str, Any]:
        return self._voice_status_payload()

    def transcribe_audio(
        self, data_url: Any, mime_type: Any = None, language: Any = None
    ) -> dict[str, Any]:
        if language is not None and not isinstance(language, str):
            raise InvalidInputError("Speech language must be text.")
        audio, normalized_mime = decode_audio_payload(data_url, mime_type)
        return self._call(self._transcribe_audio(audio, normalized_mime, language), timeout=600.0)

    async def _transcribe_audio(
        self, audio: bytes, mime_type: str, language: str | None
    ) -> dict[str, Any]:
        transcriber = self._transcriber
        if transcriber is None:
            from larpy.speech import SpeechUnavailableError

            raise SpeechUnavailableError("Local speech recognition is not configured.")
        return await asyncio.to_thread(transcriber.transcribe, audio, mime_type, language)

    # ------------------------------------------------------------------
    # Reader API (capture -> preview -> OCR -> send/save/delete)
    # ------------------------------------------------------------------

    def reader_state(self) -> dict[str, Any]:
        return self._call(self._reader_state())

    async def _reader_state(self) -> dict[str, Any]:
        return self._reader_state_payload()

    def _reader_result(
        self, *, extraction: dict[str, Any] | None = None, **extra: Any
    ) -> dict[str, Any]:
        return {"extraction": extraction, "reader": self._reader_state_payload(), **extra}

    def capture_page(self, prefer_region: Any = True) -> dict[str, Any]:
        if not isinstance(prefer_region, bool):
            raise InvalidInputError("prefer_region must be true or false.")
        return self._call(self._capture_page(prefer_region), timeout=900.0)

    async def _capture_page(self, prefer_region: bool) -> dict[str, Any]:
        reader = self._require_reader()
        result = reader.capture_page(prefer_region=prefer_region)
        if result is None:
            return {"cancelled": True, "extraction": None, "reader": self._reader_state_payload()}
        return self._reader_result(extraction=result, cancelled=False)

    def capture_fullscreen(self) -> dict[str, Any]:
        return self._call(self._capture_fullscreen(), timeout=120.0)

    async def _capture_fullscreen(self) -> dict[str, Any]:
        extraction = self._require_reader().capture_fullscreen()
        return self._reader_result(extraction=extraction)

    def import_image_path(self, path: Any) -> dict[str, Any]:
        if not isinstance(path, str) or not path.strip() or len(path) > 4096:
            raise InvalidInputError("Image path is not valid.")
        from pathlib import Path

        return self._call(self._import_image_path(Path(path)), timeout=120.0)

    async def _import_image_path(self, path: Any) -> dict[str, Any]:
        extraction = self._require_reader().import_file(path)
        return self._reader_result(extraction=extraction)

    def import_image_data_url(
        self, data_url: Any, filename: Any = None, source_kind: Any = "image_file"
    ) -> dict[str, Any]:
        if not isinstance(data_url, str):
            raise InvalidInputError("Image data must be a data URL.")
        if filename is not None and not isinstance(filename, str):
            raise InvalidInputError("Image filename must be text.")
        if not isinstance(source_kind, str):
            raise InvalidInputError("Image source kind must be text.")
        return self._call(
            self._import_image_data_url(data_url, filename, source_kind), timeout=120.0
        )

    async def _import_image_data_url(
        self, data_url: str, filename: str | None, source_kind: str
    ) -> dict[str, Any]:
        extraction = self._require_reader().import_data_url(
            data_url, filename=filename, source_kind=source_kind
        )
        return self._reader_result(extraction=extraction)

    def run_ocr(self, extraction_id: Any) -> dict[str, Any]:
        return self._call(self._run_ocr(extraction_id), timeout=300.0)

    def cancel_ocr(self) -> dict[str, bool]:
        """Terminate an active local OCR subprocess without blocking the UI loop."""
        reader = self._reader
        if reader is not None:
            reader.cancel_ocr()
        return {"cancelled": True}

    async def _run_ocr(self, extraction_id: Any) -> dict[str, Any]:
        reader = self._require_reader()
        self._emit({"type": "reader_ocr_started", "extraction_id": extraction_id})
        try:
            extraction = await reader.run_ocr(extraction_id)
        except LarpyError as exc:
            self._emit(
                {
                    "type": "reader_ocr_error",
                    "extraction_id": extraction_id,
                    "message": str(exc),
                }
            )
            raise
        return self._reader_result(extraction=extraction)

    def update_extraction_markdown(self, extraction_id: Any, markdown: Any) -> dict[str, Any]:
        return self._call(self._update_extraction_markdown(extraction_id, markdown))

    async def _update_extraction_markdown(
        self, extraction_id: Any, markdown: Any
    ) -> dict[str, Any]:
        extraction = self._require_reader().update_markdown(extraction_id, markdown)
        return self._reader_result(extraction=extraction)

    def save_extraction(self, extraction_id: Any, markdown: Any = None) -> dict[str, Any]:
        return self._call(self._save_extraction(extraction_id, markdown), timeout=60.0)

    async def _save_extraction(self, extraction_id: Any, markdown: Any) -> dict[str, Any]:
        extraction = self._require_reader().save_page(extraction_id, markdown=markdown)
        return self._reader_result(extraction=extraction)

    def get_extraction(self, extraction_id: Any) -> dict[str, Any]:
        return self._call(self._get_extraction(extraction_id))

    async def _get_extraction(self, extraction_id: Any) -> dict[str, Any]:
        return self._require_reader().get_extraction(extraction_id)

    def list_extractions(self) -> dict[str, Any]:
        return self._call(self._list_extractions())

    async def _list_extractions(self) -> dict[str, Any]:
        reader = self._require_reader()
        return {"extractions": reader.list_extractions()}

    def delete_extraction(self, extraction_id: Any) -> dict[str, Any]:
        return self._call(self._delete_extraction(extraction_id))

    async def _delete_extraction(self, extraction_id: Any) -> dict[str, Any]:
        result = self._require_reader().delete_extraction(extraction_id)
        return {"deleted": result["deleted"], "reader": self._reader_state_payload()}

    def send_extraction(
        self, extraction_id: Any, mode: Any = "explain", question: Any = None
    ) -> dict[str, Any]:
        if not isinstance(mode, str):
            raise InvalidInputError("Reader mode must be text.")
        if question is not None and not isinstance(question, str):
            raise InvalidInputError("Question must be text.")
        return self._call(self._start_extraction_turn(extraction_id, mode, question))

    async def _start_extraction_turn(
        self, extraction_id: Any, mode: str, question: str | None
    ) -> dict[str, Any]:
        try:
            normalized = normalize_reader_mode(mode)
        except ValueError as exc:
            raise InvalidInputError(str(exc)) from exc
        if normalized == "ask" and (question is None or not question.strip()):
            raise InvalidInputError("Enter a question about this page.")
        record = self._require_reader().require_extraction(extraction_id)
        content = record.markdown.strip()
        if not content:
            raise InvalidInputError(
                "Run OCR or type extracted text before sending this page to the model."
            )
        if normalized == "ask" and question is not None:
            content = f"{content}\n\n---\n\nUser question about this page:\n{question.strip()}"
        source = MessageSource(
            kind=f"extraction:{normalized}",
            label=record.source_label,
            extraction_id=record.id,
        )
        return await self._start_turn(content, source=source)

    def cancel_turn(self) -> dict[str, Any]:
        return self._call(self._cancel_turn())

    async def _cancel_turn(self) -> dict[str, Any]:
        task = self._active_task
        if task is None or task.done():
            return {"cancelled": False}
        task.cancel()
        return {"cancelled": True}

    async def _run_turn(
        self, text: str, turn_id: str, *, source: MessageSource | None = None
    ) -> None:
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
            async for delta in service.stream_reply(text, source=source):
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
