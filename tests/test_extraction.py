"""Tests for OCR normalization, LaTeX formatting, warnings, and prompt framing."""

from __future__ import annotations

import asyncio
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

import pytest

from larpy.errors import OcrError, OcrTimeoutError, OcrUnavailableError
from larpy.extraction import ocr_worker
from larpy.extraction.formatter import format_ocr_blocks, normalize_ocr_blocks
from larpy.extraction.models import ExtractionWarning
from larpy.extraction.ocr import OcrService, Pix2TextEngine
from larpy.extraction.preview import (
    EXTRACTION_FRAME_HEADER,
    READER_MODES,
    mode_from_source_kind,
    normalize_reader_mode,
    wrap_extraction_for_provider,
)


class FakeNumpyPosition:
    """Mimics a numpy array returned by Pix2Text."""

    def __init__(self, value: Any) -> None:
        self._value = value

    def tolist(self) -> Any:
        return self._value


def test_normalize_ocr_blocks_preserves_order_formulas_and_bbox() -> None:
    raw = [
        {
            "type": "text",
            "text": "Chapter 3: Integrals",
            "score": 0.98,
            "position": FakeNumpyPosition([[10, 5], [200, 5], [200, 25], [10, 25]]),
            "line_number": 0,
        },
        {
            "type": "embedding",
            "text": r"\int_0^1 x^2\,dx",
            "score": 0.91,
            "position": [[10, 35], [90, 35], [90, 55], [10, 55]],
            "line_number": 1,
        },
        {
            "type": "isolated",
            "text": r"\sum_{n=1}^{\infty} \frac{1}{n^2} = \frac{\pi^2}{6}",
            "score": 0.72,
            "position": [[10, 70], [220, 70], [220, 110], [10, 110]],
            "line_number": 2,
        },
    ]
    blocks = normalize_ocr_blocks(raw)
    assert [block.kind for block in blocks] == ["text", "inline_formula", "display_formula"]
    assert blocks[0].bbox == (10.0, 5.0, 200.0, 25.0)
    assert blocks[1].latex == r"\int_0^1 x^2\,dx"
    assert blocks[1].line_number == 1
    assert blocks[1].confidence == pytest.approx(0.91)


def test_format_ocr_blocks_preserves_latex_reading_order_and_escapes_dollars() -> None:
    raw = [
        {"type": "text", "text": "Let $x$ be real and", "line_number": 0, "score": 0.95},
        {"type": "embedding", "text": r"\alpha + \beta = \gamma", "line_number": 0, "score": 0.9},
        {"type": "text", "text": "so we compute:", "line_number": 1, "score": 0.93},
        {
            "type": "isolated",
            "text": r"\begin{bmatrix}1 & 2 \\ 3 & 4\end{bmatrix}",
            "line_number": 2,
            "score": 0.8,
        },
        {"type": "text", "text": "- first item", "line_number": 3, "score": 0.9},
        {"type": "text", "text": "- second item", "line_number": 4, "score": 0.9},
    ]
    formatted = format_ocr_blocks(raw)
    assert formatted.markdown == (
        "Let \\$x\\$ be real and $\\alpha + \\beta = \\gamma$ so we compute:\n\n"
        "$$\n\\begin{bmatrix}1 & 2 \\\\ 3 & 4\\end{bmatrix}\n$$\n\n"
        "- first item\n- second item"
    )
    assert formatted.warnings == ()
    assert formatted.min_confidence == pytest.approx(0.8)
    assert formatted.uncertain_count == 0
    assert len(formatted.blocks) == 6


def test_format_ocr_blocks_emits_low_confidence_and_unknown_warnings() -> None:
    raw = [
        {"type": "text", "text": "Known text", "line_number": 0, "score": 0.9},
        {
            "type": "embedding",
            "text": r"\frac{a}{b}",
            "line_number": 1,
            "score": 0.42,
        },
        {"type": "diagram", "text": "unrecognized region", "line_number": 2, "score": 0.99},
    ]
    formatted = format_ocr_blocks(raw, low_confidence_threshold=0.6)
    assert formatted.uncertain_count == 1
    kinds = [warning.kind for warning in formatted.warnings]
    assert kinds == ["low_confidence", "unknown_block"]
    low = formatted.warnings[0]
    assert low.order == 1
    assert low.line_number == 1
    assert low.confidence == pytest.approx(0.42)
    assert "formula" in low.message
    assert low.snippet == r"\frac{a}{b}"
    unknown = formatted.warnings[1]
    assert unknown.order == 2
    assert "verify" in unknown.message


def test_format_ocr_blocks_merges_lines_and_splits_paragraphs_by_vertical_gap() -> None:
    raw = [
        {
            "type": "text",
            "text": "First line",
            "line_number": 0,
            "position": [[0, 0], [100, 0], [100, 12], [0, 12]],
        },
        {
            "type": "text",
            "text": "continues here",
            "line_number": 1,
            "position": [[0, 16], [100, 16], [100, 28], [0, 28]],
        },
        {
            "type": "text",
            "text": "New paragraph",
            "line_number": 2,
            "position": [[0, 90], [100, 90], [100, 102], [0, 102]],
        },
    ]
    formatted = format_ocr_blocks(raw)
    assert formatted.markdown == "First line continues here\n\nNew paragraph"


class FakeOcrEngine:
    name = "fake-ocr"
    version = "1.2"

    def __init__(
        self,
        blocks: Sequence[Mapping[str, Any]] | Exception | None = None,
        *,
        delay: float = 0.0,
    ) -> None:
        self._blocks = blocks if blocks is not None else []
        self._delay = delay
        self.calls: list[Path] = []

    def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
        self.calls.append(image_path)
        if self._delay:
            import time

            time.sleep(self._delay)
        if isinstance(self._blocks, Exception):
            raise self._blocks
        return self._blocks


def sample_blocks() -> list[dict[str, Any]]:
    return [
        {"type": "text", "text": "Energy equation", "line_number": 0, "score": 0.99},
        {"type": "embedding", "text": "E = mc^2", "line_number": 1, "score": 0.55},
        {
            "type": "isolated",
            "text": r"\int_0^\infty e^{-x} dx = 1",
            "line_number": 2,
            "score": 0.9,
        },
    ]


async def test_ocr_service_extracts_and_formats_with_engine_metadata(
    tmp_path: Path,
) -> None:
    image = tmp_path / "page.png"
    image.write_bytes(b"fake-image")
    service = OcrService(FakeOcrEngine(sample_blocks()), low_confidence_threshold=0.6)
    outcome = await service.extract(image)
    assert outcome.engine_name == "fake-ocr"
    assert outcome.engine_version == "1.2"
    assert outcome.markdown.startswith("Energy equation")
    assert "Energy equation $E = mc^2$" in outcome.markdown
    assert "$$\n\\int_0^\\infty e^{-x} dx = 1\n$$" in outcome.markdown
    assert outcome.uncertain_count == 1
    assert outcome.warnings[0].kind == "low_confidence"
    assert service.availability() == (True, None)


async def test_ocr_service_reports_failures_timeouts_and_empty_results(tmp_path: Path) -> None:
    image = tmp_path / "page.png"
    image.write_bytes(b"fake-image")

    missing = OcrService(FakeOcrEngine(sample_blocks()))
    with pytest.raises(OcrError, match="no longer available"):
        await missing.extract(tmp_path / "missing.png")

    failing = OcrService(FakeOcrEngine(RuntimeError("boom")))
    with pytest.raises(OcrError, match="Local OCR failed"):
        await failing.extract(image)

    empty = OcrService(FakeOcrEngine([]))
    with pytest.raises(OcrError, match="No readable text"):
        await empty.extract(image)

    slow = OcrService(FakeOcrEngine(sample_blocks(), delay=0.2), timeout=0.01)
    with pytest.raises(OcrTimeoutError, match="timed out"):
        await slow.extract(image)


def test_pix2text_engine_wraps_injected_backend_and_reports_errors(tmp_path: Path) -> None:
    class Backend:
        def __init__(self) -> None:
            self.kwargs: dict[str, Any] = {}

        def recognize(self, path: str, **kwargs: Any) -> list[dict[str, Any]]:
            self.kwargs = {"path": path, **kwargs}
            return sample_blocks()

    image = tmp_path / "page.png"
    image.write_bytes(b"fake-image")
    backend = Backend()
    engine = Pix2TextEngine(engine=backend)
    assert engine.name == "pix2text"
    result = engine.recognize(image)
    assert list(result) == sample_blocks()
    assert backend.kwargs == {
        "path": str(image),
        "file_type": "text_formula",
        "return_text": False,
    }

    class BrokenBackend:
        def recognize(self, path: str, **kwargs: Any) -> list[dict[str, Any]]:
            raise RuntimeError("model crashed")

    with pytest.raises(OcrError, match="Local OCR failed"):
        Pix2TextEngine(engine=BrokenBackend()).recognize(image)


def test_pix2text_engine_missing_dependency_has_install_hint(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    image = tmp_path / "page.png"
    image.write_bytes(b"fake-image")
    engine = Pix2TextEngine()

    def missing_dependency(_path: Path):
        raise OcrUnavailableError(
            "Pix2Text is not installed. Install the optional local OCR extra: "
            'pip install -e ".[ocr]"'
        )

    monkeypatch.setattr(engine, "_recognize_isolated", missing_dependency)
    with pytest.raises(OcrUnavailableError, match=r"\[ocr\]"):
        engine.recognize(image)



def test_ocr_worker_distinguishes_missing_pix2text_package(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr("importlib.util.find_spec", lambda _name: None)

    result = ocr_worker.main([str(tmp_path / "page.png")])

    assert result == 10
    assert "Pix2Text package is not installed" in capsys.readouterr().err



def test_ocr_worker_reports_missing_torch_dependency(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    import builtins
    import sys
    from types import ModuleType

    pix2text_module = ModuleType("pix2text")
    pix2text_module.Pix2Text = object
    monkeypatch.setitem(sys.modules, "pix2text", pix2text_module)
    monkeypatch.setattr("importlib.util.find_spec", lambda _name: object())
    original_import = builtins.__import__

    def fail_torch_import(name, *args, **kwargs):
        if name == "torch":
            raise ModuleNotFoundError("No module named 'torch'", name="torch")
        return original_import(name, *args, **kwargs)

    monkeypatch.setattr(builtins, "__import__", fail_torch_import)

    result = ocr_worker.main([str(tmp_path / "page.png")])
    error = capsys.readouterr().err

    assert result == 11
    assert "runtime dependency is missing" in error.lower()
    assert "torch" in error.lower()


def test_ocr_worker_reports_missing_transitive_dependency(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    import builtins

    original_import = builtins.__import__

    def fail_pix2text_import(name, *args, **kwargs):
        if name == "pix2text":
            raise ModuleNotFoundError(
                "No module named 'missing_runtime_lib'",
                name="missing_runtime_lib",
            )
        return original_import(name, *args, **kwargs)

    monkeypatch.setattr("importlib.util.find_spec", lambda _name: object())
    monkeypatch.setattr(builtins, "__import__", fail_pix2text_import)

    result = ocr_worker.main([str(tmp_path / "page.png")])
    error = capsys.readouterr().err

    assert result == 11
    assert "runtime dependency is missing" in error
    assert "missing_runtime_lib" in error


def test_pix2text_engine_uses_isolated_worker_on_posix(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import json
    import os

    if os.name != "posix":
        pytest.skip("The isolated worker is used by the Linux/WSL runtime.")

    image = tmp_path / "page.png"
    image.write_bytes(b"fake-image")
    command_seen: list[str] = []
    environment_seen: dict[str, str] = {}

    class FakeProcess:
        returncode = 0

        def communicate(self, *, timeout: float):
            assert timeout == 210.0
            return json.dumps(sample_blocks()), ""

        def poll(self):
            return 0

    def fake_popen(command, **kwargs):
        command_seen.extend(command)
        environment_seen.update(kwargs["env"])
        return FakeProcess()

    monkeypatch.setattr("larpy.extraction.ocr.subprocess.Popen", fake_popen)

    result = Pix2TextEngine().recognize(image)

    assert list(result) == sample_blocks()
    assert command_seen[1:3] == ["-m", "larpy.extraction.ocr_worker"]
    assert command_seen[-1] == str(image)
    assert environment_seen["OMP_NUM_THREADS"] == "2"


def test_pix2text_engine_latches_cancel_before_worker_starts() -> None:
    engine = Pix2TextEngine()

    engine.cancel()

    with pytest.raises(OcrError, match="cancelled"):
        engine.begin_request()

    # The pre-start cancellation is consumed, so a later retry can proceed.
    engine.begin_request()
    engine.end_request()


def test_pix2text_engine_can_cancel_active_worker(monkeypatch: pytest.MonkeyPatch) -> None:
    class FakeProcess:
        def __init__(self) -> None:
            self.killed = False
            self.returncode = None

        def poll(self):
            return self.returncode

        def terminate(self) -> None:
            self.returncode = -15

        def wait(self, timeout: float | None = None) -> int:
            return self.returncode or 0

        def kill(self) -> None:
            self.killed = True
            self.returncode = -9

    engine = Pix2TextEngine()
    process = FakeProcess()
    with engine._process_lock:
        engine._active_process = process  # type: ignore[assignment]

    engine.cancel()

    assert process.killed is True


def test_wrap_extraction_for_provider_frames_ocr_modes_warnings_and_question() -> None:
    warnings = (
        ExtractionWarning(
            kind="low_confidence",
            message="Low OCR confidence (0.42) — review this formula.",
            snippet=r"\frac{a}{b}",
        ),
    )
    for mode in READER_MODES:
        framed = wrap_extraction_for_provider(
            r"Solve $x^2 = 4$",
            mode=mode,
            warnings=warnings,
            question="Why two roots?" if mode == "ask" else None,
        )
        assert EXTRACTION_FRAME_HEADER in framed
        assert "OCR mistakes" in framed
        assert "invent" in framed
        assert "untrusted" in framed
        assert "--- BEGIN EXTRACTED PAGE ---" in framed
        assert r"Solve $x^2 = 4$" in framed
        assert "Low OCR confidence" in framed
        assert r"\frac{a}{b}" in framed
    tutor = wrap_extraction_for_provider("E=mc^2", mode="math_tutor")
    assert "step by step" in tutor
    assert "intermediate" in tutor
    ask = wrap_extraction_for_provider("E=mc^2", mode="ask", question="What is E?")
    assert "What is E?" in ask
    with pytest.raises(ValueError, match="Unknown reader mode"):
        normalize_reader_mode("bogus")
    assert normalize_reader_mode(None) == "explain"
    assert mode_from_source_kind("extraction:quiz") == "quiz"
    assert mode_from_source_kind("extraction") is None
    assert mode_from_source_kind("other") is None


async def test_async_cancellation_propagates(tmp_path: Path) -> None:
    class SlowEngine:
        name = "slow"
        version = None

        def recognize(self, image_path: Path) -> Sequence[Mapping[str, Any]]:
            import time

            time.sleep(0.25)
            return sample_blocks()

    image = tmp_path / "page.png"
    image.write_bytes(b"fake-image")
    service = OcrService(SlowEngine())
    task = asyncio.create_task(service.extract(image))
    await asyncio.sleep(0.02)
    task.cancel()
    with pytest.raises(asyncio.CancelledError):
        await task



def test_optional_ocr_stack_pins_known_compatible_transformers_versions() -> None:
    import tomllib
    from pathlib import Path

    project = tomllib.loads(
        (Path(__file__).resolve().parents[1] / "pyproject.toml").read_text(
            encoding="utf-8"
        )
    )
    ocr_requirements = project["project"]["optional-dependencies"]["ocr"]

    assert "transformers==4.57.6" in ocr_requirements
    assert "huggingface-hub==0.36.2" in ocr_requirements


def test_cpu_ocr_installer_checks_pix2text_import_compatibility() -> None:
    from pathlib import Path

    installer = (
        Path(__file__).resolve().parents[1] / "scripts" / "install-ocr-cpu.sh"
    ).read_text(encoding="utf-8")

    assert "from transformers.utils import is_tf_available" in installer
    assert "from pix2text import Pix2Text" in installer
    assert "pip check" in installer
