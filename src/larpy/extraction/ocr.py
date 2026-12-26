"""Local CPU OCR engine integration and extraction orchestration.

Pix2Text is an optional dependency (``pip install -e ".[ocr]"``). It is imported
lazily so the rest of L.A.R.P.Y. works without installing CPU inference packages.
Recognition runs locally; no captured image is uploaded by this module. Pix2Text
itself may download model weights on first initialization unless they are already
cached locally (which requires network access but does not upload the image).
"""

from __future__ import annotations

import asyncio
import contextlib
import importlib.util
import json
import os
import subprocess
import sys
import threading
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Protocol

from larpy.errors import OcrError, OcrTimeoutError, OcrUnavailableError
from larpy.extraction.formatter import DEFAULT_LOW_CONFIDENCE, format_ocr_blocks
from larpy.extraction.models import ExtractionBlock, ExtractionWarning

DEFAULT_OCR_TIMEOUT = 225.0
_PIX2TEXT_PROCESS_TIMEOUT = 210.0
_PIX2TEXT_INSTALL_HINT = 'Install the optional local OCR extra: pip install -e ".[ocr]"'


class OcrEngine(Protocol):
    """Synchronous local OCR backend returning Pix2Text-style raw blocks."""

    @property
    def name(self) -> str: ...

    @property
    def version(self) -> str | None: ...

    def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]: ...


@dataclass(frozen=True, slots=True)
class ExtractionOutcome:
    """Formatted OCR output plus engine metadata."""

    markdown: str
    blocks: tuple[ExtractionBlock, ...]
    warnings: tuple[ExtractionWarning, ...]
    engine_name: str
    engine_version: str | None
    min_confidence: float | None
    uncertain_count: int


class Pix2TextEngine:
    """Lazy, CPU-only Pix2Text adapter.

    Model construction is deferred until the first recognition call so startup
    and ordinary chat never pay the import/model-loading cost.
    """

    def __init__(self, *, engine: Any | None = None) -> None:
        self._engine = engine
        self._lock = threading.Lock()
        self._process_lock = threading.Lock()
        self._active_process: subprocess.Popen[str] | None = None
        self._cancel_requested = threading.Event()
        self._request_active = False
        self._version: str | None = None

    @property
    def name(self) -> str:
        return "pix2text"

    @property
    def version(self) -> str | None:
        if self._version is None:
            try:
                from importlib.metadata import version

                self._version = version("pix2text")
            except Exception:
                self._version = None
        return self._version

    def _ensure_engine(self) -> Any:
        if self._engine is not None:
            return self._engine
        try:
            from pix2text import Pix2Text  # type: ignore[import-not-found]
        except ImportError as exc:
            raise OcrUnavailableError(
                f"Local OCR engine Pix2Text is not installed. {_PIX2TEXT_INSTALL_HINT}"
            ) from exc
        except Exception as exc:  # pragma: no cover - broken optional install
            raise OcrUnavailableError(
                f"Local OCR engine Pix2Text could not be imported: {type(exc).__name__}. "
                f"{_PIX2TEXT_INSTALL_HINT}"
            ) from exc
        try:
            # device="cpu" keeps OCR usable without CUDA. Tables are disabled
            # because the Reader focuses on text + mathematical formulas.
            self._engine = Pix2Text.from_config(
                enable_formula=True,
                enable_table=False,
                device="cpu",
            )
        except Exception as exc:
            raise OcrError(
                f"Local OCR engine failed to initialize ({type(exc).__name__}). "
                "Check that the OCR models are available locally and try again."
            ) from exc
        return self._engine

    def begin_request(self) -> None:
        with self._process_lock:
            if self._cancel_requested.is_set():
                self._cancel_requested.clear()
                raise OcrError("Local OCR was cancelled.")
            self._request_active = True

    def end_request(self) -> None:
        with self._process_lock:
            self._request_active = False
            self._cancel_requested.clear()

    def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
        # In WSL/Linux, isolate torch/Pix2Text in a child process. A stuck native
        # CPU kernel can then be terminated without wedging the asyncio loop or
        # leaving a non-cancellable executor thread behind.
        if self._engine is None and os.name == "posix":
            return self._recognize_isolated(image_path)

        with self._lock:
            engine = self._ensure_engine()
            try:
                result = engine.recognize(
                    str(image_path),
                    file_type="text_formula",
                    return_text=False,
                )
            except OcrError:
                raise
            except Exception as exc:
                raise OcrError(
                    f"Local OCR failed while processing the image ({type(exc).__name__})."
                ) from exc
        if isinstance(result, Mapping):
            return [result]
        if not isinstance(result, list):
            raise OcrError("Local OCR returned an unexpected result format.")
        return [block for block in result if isinstance(block, Mapping)]

    def _recognize_isolated(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
        command = [
            sys.executable,
            "-m",
            "larpy.extraction.ocr_worker",
            str(Path(image_path)),
        ]
        environment = os.environ.copy()
        environment.update(
            {
                "OMP_NUM_THREADS": "2",
                "MKL_NUM_THREADS": "2",
                "OPENBLAS_NUM_THREADS": "2",
                "NUMEXPR_NUM_THREADS": "2",
                "PYTHONUNBUFFERED": "1",
            }
        )
        process: subprocess.Popen[str] | None = None
        try:
            process = subprocess.Popen(
                command,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                encoding="utf-8",
                errors="replace",
                env=environment,
            )
            with self._process_lock:
                self._active_process = process
                cancelled_before_start = self._cancel_requested.is_set()
            if cancelled_before_start:
                self._stop_process(process)
                raise OcrError("Local OCR was cancelled.")
            try:
                stdout, stderr = process.communicate(timeout=_PIX2TEXT_PROCESS_TIMEOUT)
                stdout = stdout or ""
                stderr = stderr or ""
            except subprocess.TimeoutExpired as exc:
                self._stop_process(process)
                raise OcrTimeoutError(
                    "Local OCR exceeded its 210-second CPU limit. "
                    "Try a smaller screenshot or run OCR on a clearer crop."
                ) from exc
        except OcrError:
            raise
        except OSError as exc:
            raise OcrError(
                f"Could not start the isolated OCR worker ({type(exc).__name__}): {exc}"
            ) from exc
        finally:
            if process is not None:
                with self._process_lock:
                    if self._active_process is process:
                        self._active_process = None

        if process is None:
            raise OcrError("The isolated OCR worker did not start.")
        if self._cancel_requested.is_set():
            raise OcrError("Local OCR was cancelled.")
        if process.returncode == 10:
            detail = stderr.strip() or "Pix2Text is not installed."
            raise OcrUnavailableError(f"{detail} {_PIX2TEXT_INSTALL_HINT}")
        if process.returncode == 11:
            detail = next(
                (line.strip() for line in stderr.splitlines() if line.strip()),
                "Pix2Text dependencies could not be imported.",
            )
            raise OcrUnavailableError(
                f"{detail} The OCR installation is incomplete or incompatible. "
                f"Repair it with: bash scripts/install-ocr-cpu.sh "
                f"(using the same Python environment as L.A.R.P.Y.)."
            )
        if process.returncode != 0:
            error_lines = stderr.strip().splitlines()
            if error_lines:
                summary = error_lines[-1]
            else:
                summary = f"Worker exited with code {process.returncode}."
            raise OcrError(f"Local OCR worker failed: {summary}")

        try:
            raw_blocks = json.loads(stdout)
        except json.JSONDecodeError as exc:
            error_lines = stderr.strip().splitlines()
            summary = error_lines[-1] if error_lines else "The OCR worker returned invalid JSON."
            raise OcrError(f"Local OCR returned invalid output: {summary}") from exc
        if isinstance(raw_blocks, Mapping):
            return [raw_blocks]
        if not isinstance(raw_blocks, list):
            raise OcrError("Local OCR returned an unexpected result format.")
        return [block for block in raw_blocks if isinstance(block, Mapping)]

    @staticmethod
    def _stop_process(process: subprocess.Popen[str]) -> None:
        if process.poll() is not None:
            return
        process.terminate()
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)

    def cancel(self) -> None:
        """Terminate the active OCR process, including a request not yet spawned."""
        with self._process_lock:
            # Latch cancellation even if the OCR coroutine has not reached
            # begin_request yet. begin_request consumes this flag and aborts.
            self._cancel_requested.set()
            process = self._active_process
        if process is not None and process.poll() is None:
            # Do not block the Qt thread waiting for model teardown.
            # The worker's communicate() call reaps the killed child.
            with contextlib.suppress(OSError):
                process.kill()


def ocr_availability() -> tuple[bool, str | None]:
    """Return ``(available, reason)`` without importing heavy OCR modules."""
    if importlib.util.find_spec("pix2text") is not None:
        return True, None
    return False, f"Pix2Text is not installed. {_PIX2TEXT_INSTALL_HINT}"


class OcrService:
    """Runs a local OCR engine off the event loop and formats extracted blocks."""

    def __init__(
        self,
        engine: OcrEngine,
        *,
        timeout: float = DEFAULT_OCR_TIMEOUT,
        low_confidence_threshold: float = DEFAULT_LOW_CONFIDENCE,
    ) -> None:
        if timeout <= 0:
            raise ValueError("OCR timeout must be greater than zero.")
        self._engine = engine
        self._timeout = timeout
        self._low_confidence_threshold = low_confidence_threshold

    @property
    def engine_name(self) -> str:
        return self._engine.name

    @property
    def engine_version(self) -> str | None:
        return self._engine.version

    def availability(self) -> tuple[bool, str | None]:
        """Report whether the configured engine is usable without loading models."""
        if isinstance(self._engine, Pix2TextEngine):
            return ocr_availability()
        return True, None

    def cancel(self) -> None:
        """Stop an active engine process where the backend supports cancellation."""
        cancel = getattr(self._engine, "cancel", None)
        if callable(cancel):
            cancel()

    async def extract(self, image_path: Path) -> ExtractionOutcome:
        path = Path(image_path)
        if not await asyncio.to_thread(path.is_file):
            raise OcrError("The image for OCR is no longer available. Capture or import it again.")
        begin_request = getattr(self._engine, "begin_request", None)
        end_request = getattr(self._engine, "end_request", None)
        request_started = False
        try:
            if callable(begin_request):
                begin_request()
                request_started = True
            raw_blocks = await asyncio.wait_for(
                asyncio.to_thread(self._engine.recognize, path),
                timeout=self._timeout,
            )
        except TimeoutError as exc:
            cancel = getattr(self._engine, "cancel", None)
            if callable(cancel):
                cancel()
            raise OcrTimeoutError(
                f"Local OCR timed out after {self._timeout:g} seconds. Try a smaller image."
            ) from exc
        except OcrError:
            raise
        except Exception as exc:
            raise OcrError(
                f"Local OCR failed ({type(exc).__name__}). Check the image and OCR installation."
            ) from exc
        finally:
            if request_started and callable(end_request):
                end_request()
        formatted = format_ocr_blocks(
            raw_blocks,
            low_confidence_threshold=self._low_confidence_threshold,
        )
        if not formatted.markdown.strip():
            raise OcrError("No readable text or mathematical formulas were recognized.")
        return ExtractionOutcome(
            markdown=formatted.markdown,
            blocks=formatted.blocks,
            warnings=formatted.warnings,
            engine_name=self._engine.name,
            engine_version=self._engine.version,
            min_confidence=formatted.min_confidence,
            uncertain_count=formatted.uncertain_count,
        )


def create_ocr_service(engine: OcrEngine | None = None) -> OcrService:
    """Create the default local OCR service (Pix2Text unless injected)."""
    return OcrService(engine if engine is not None else Pix2TextEngine())
