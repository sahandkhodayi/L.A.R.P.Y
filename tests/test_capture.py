"""Tests for local capture infrastructure (no real screen capture required)."""

from __future__ import annotations

import base64
import io
import stat
import subprocess
import sys
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

import pytest
from PIL import Image

from larpy.capture import base as capture_base
from larpy.capture import linux as linux_module
from larpy.capture import windows as windows_module
from larpy.capture.base import (
    CaptureCapabilities,
    CaptureResult,
    RawCapture,
    format_source_label,
)
from larpy.capture.image_input import decode_image_data_url, inspect_image, read_image_file
from larpy.capture.linux import LinuxCaptureAdapter
from larpy.capture.manager import CaptureManager, create_capture_manager
from larpy.capture.selector import normalize_region
from larpy.capture.store import CaptureStore, encode_preview_data_url, validate_image_bytes
from larpy.capture.wsl import detect_wsl_environment, wsl_capture_notes
from larpy.errors import CaptureError


def make_png(
    color: tuple[int, int, int] = (10, 120, 200), size: tuple[int, int] = (64, 48)
) -> bytes:
    image = Image.new("RGB", size, color)
    buffer = io.BytesIO()
    image.save(buffer, format="PNG")
    return buffer.getvalue()


def make_jpeg(size: tuple[int, int] = (80, 60)) -> bytes:
    image = Image.new("RGB", size, (200, 100, 50))
    buffer = io.BytesIO()
    image.save(buffer, format="JPEG")
    return buffer.getvalue()


def make_raw(
    data: bytes | None = None,
    *,
    kind: str = "screen_region",
    method: str = "fake",
) -> RawCapture:
    raw_bytes = make_png() if data is None else data
    width, height, image_format = validate_image_bytes(raw_bytes)
    return RawCapture(
        image_bytes=raw_bytes,
        image_format=image_format,
        width=width,
        height=height,
        source_kind=kind,
        method=method,
        display_backend="Test backend",
        captured_at=datetime(2026, 12, 20, 12, 45, tzinfo=UTC),
    )


def test_validate_image_bytes_and_preview_encoding() -> None:
    png = make_png()
    assert validate_image_bytes(png) == (64, 48, "PNG")
    jpeg = make_jpeg()
    assert validate_image_bytes(jpeg) == (80, 60, "JPEG")

    preview = encode_preview_data_url(png, max_dimension=32)
    assert preview.startswith("data:image/jpeg;base64,")
    decoded = base64.b64decode(preview.split(",", 1)[1])
    with Image.open(io.BytesIO(decoded)) as image:
        assert max(image.size) <= 32

    rgba = io.BytesIO()
    Image.new("RGBA", (12, 12), (255, 0, 0, 120)).save(rgba, format="PNG")
    assert encode_preview_data_url(rgba.getvalue()).startswith("data:image/jpeg;base64,")

    for invalid in (b"", b"not an image", b"\x89PNG\r\n\x1a\n"):
        with pytest.raises(CaptureError):
            validate_image_bytes(invalid)


def test_validate_image_bytes_rejects_unsupported_format_and_size(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    gif = io.BytesIO()
    Image.new("RGB", (8, 8)).save(gif, format="GIF")
    with pytest.raises(CaptureError, match="Unsupported image format"):
        validate_image_bytes(gif.getvalue())

    import larpy.capture.store as store_module

    monkeypatch.setattr(store_module, "MAX_IMAGE_BYTES", 10)
    with pytest.raises(CaptureError, match="too large"):
        validate_image_bytes(make_png())


def test_decode_data_url_and_inspect_image() -> None:
    png = make_png()
    encoded = base64.b64encode(png).decode("ascii")
    assert decode_image_data_url(f"data:image/png;base64,{encoded}") == png
    assert inspect_image(png) == (64, 48, "PNG")
    jpeg = make_jpeg()
    jpeg_encoded = base64.b64encode(jpeg).decode("ascii")
    assert inspect_image(decode_image_data_url(f"data:image/jpeg;base64,{jpeg_encoded}")) == (
        80,
        60,
        "JPEG",
    )

    for invalid in (
        "",
        "not-a-data-url",
        "data:text/plain;base64,aGVsbG8=",
        "data:image/svg+xml;base64,PHN2Zz4=",
        "data:image/png;base64,***",
        123,
    ):
        with pytest.raises(CaptureError):
            decode_image_data_url(invalid)  # type: ignore[arg-type]

    with pytest.raises(CaptureError, match="too large"):
        decode_image_data_url(f"data:image/png;base64,{encoded}", max_bytes=10)


def test_read_image_file_validation(tmp_path: Path) -> None:
    path = tmp_path / "image.png"
    path.write_bytes(make_png())
    assert read_image_file(path) == make_png()
    with pytest.raises(CaptureError):
        read_image_file(tmp_path / "missing.png")
    with pytest.raises(CaptureError, match="too large"):
        read_image_file(path, max_bytes=5)
    with pytest.raises(CaptureError):
        read_image_file(tmp_path)


def test_capture_store_managed_lifecycle(tmp_path: Path) -> None:
    store = CaptureStore(tmp_path / "captures")
    raw = make_raw()
    result = store.save_raw(raw)
    assert result.capture_id in store.temp_path(result.capture_id).name  # type: ignore[union-attr]
    assert store.temp_path(result.capture_id).is_file()  # type: ignore[union-attr]
    assert result.width == 64
    assert result.height == 48
    assert result.sha256
    assert result.source_label.startswith("Captured page · ")
    assert store.preview_data_url(result.capture_id).startswith("data:image/jpeg;base64,")
    if sys.platform != "win32":
        assert stat.S_IMODE(store.temp_dir.stat().st_mode) == 0o700
        assert stat.S_IMODE(store.temp_path(result.capture_id).stat().st_mode) == 0o600  # type: ignore[union-attr]

    saved = store.persist(result.capture_id)
    assert saved.is_file()
    assert store.temp_path(result.capture_id) is None
    assert store.saved_path(result.capture_id) == saved
    assert store.preview_data_url(result.capture_id).startswith("data:image/jpeg;base64,")
    assert store.discard(result.capture_id) is False
    assert store.discard_saved_path(str(saved)) is True
    assert not saved.exists()
    assert store.discard_saved_path(str(tmp_path / "outside.png")) is False
    outside = tmp_path / "outside.png"
    outside.write_bytes(make_png())
    assert store.discard_saved_path(str(outside)) is False
    assert outside.exists()

    for bad_id in ("../etc/passwd", "", "abc", "A" * 32):
        with pytest.raises(CaptureError):
            store.temp_path(bad_id)
        with pytest.raises(CaptureError):
            store.discard(bad_id)


def test_capture_store_cleanup_temp_and_require(tmp_path: Path) -> None:
    store = CaptureStore(tmp_path / "captures")
    first = store.save_raw(make_raw())
    second = store.save_raw(make_raw(kind="screen_full"))
    assert store.cleanup_temp() == 2
    assert store.temp_path(first.capture_id) is None
    assert store.temp_path(second.capture_id) is None
    with pytest.raises(CaptureError, match="no longer available"):
        store.require_temp_path(first.capture_id)


def test_source_labels() -> None:
    moment = datetime(2026, 12, 20, 12, 45, tzinfo=UTC)
    time_text = capture_base.format_capture_time(moment)
    assert format_source_label("screen_region", moment) == f"Captured page · {time_text}"
    assert format_source_label("screen_full", moment) == f"Full screen capture · {time_text}"
    assert format_source_label("clipboard", moment) == f"Clipboard image · {time_text}"
    assert (
        format_source_label("image_file", moment, "C:\\secret\\page.png")
        == f"Imported image · page.png · {time_text}"
    )


class FakeAdapter:
    name = "fake"

    def __init__(
        self,
        *,
        region: bool = True,
        fullscreen: bool = True,
        raw: RawCapture | None = None,
        cancel_region: bool = False,
    ) -> None:
        self._region = region
        self._fullscreen = fullscreen
        self._raw = raw or make_raw()
        self._cancel_region = cancel_region
        self.calls: list[str] = []

    def capabilities(self) -> CaptureCapabilities:
        return CaptureCapabilities(
            platform="test",
            region=self._region,
            fullscreen=self._fullscreen,
            methods=("fake-region", "fake-fullscreen"),
            notes=("Fake adapter note.",),
        )

    def capture_fullscreen(self) -> RawCapture:
        self.calls.append("fullscreen")
        return self._raw

    def capture_region(self) -> RawCapture | None:
        self.calls.append("region")
        if self._cancel_region:
            return None
        return self._raw


def test_manager_capture_region_cancel_fallback_and_errors(tmp_path: Path) -> None:
    store = CaptureStore(tmp_path / "captures")
    adapter = FakeAdapter()
    manager = CaptureManager(store, adapter, display_backend="Test backend")
    capabilities = manager.capabilities()
    assert capabilities.region is True
    assert capabilities.fullscreen is True
    assert capabilities.image_import is True
    assert capabilities.clipboard_paste is True
    assert capabilities.drag_drop is True
    assert "Fake adapter note." in capabilities.notes

    captured = manager.capture_page()
    assert isinstance(captured, CaptureResult)
    assert adapter.calls == ["region"]
    assert manager.preview_data_url(captured.capture_id).startswith("data:image/jpeg;base64,")
    assert manager.discard(captured.capture_id) is True

    cancelled_adapter = FakeAdapter(cancel_region=True)
    cancelled_manager = CaptureManager(store, cancelled_adapter)
    assert cancelled_manager.capture_page() is None
    assert cancelled_adapter.calls == ["region"]

    full_only = FakeAdapter(region=False, fullscreen=True)
    full_manager = CaptureManager(store, full_only)
    result = full_manager.capture_page()
    assert result is not None
    assert full_only.calls == ["fullscreen"]
    assert result.source_kind == "screen_region"

    none_adapter = FakeAdapter(region=False, fullscreen=False)
    none_manager = CaptureManager(store, none_adapter)
    with pytest.raises(CaptureError, match="Import image"):
        none_manager.capture_page()
    with pytest.raises(CaptureError, match="Import image"):
        none_manager.capture_fullscreen()


def test_manager_import_file_and_data_url(tmp_path: Path) -> None:
    store = CaptureStore(tmp_path / "captures")
    manager = CaptureManager(store, FakeAdapter(region=False, fullscreen=False))

    image_path = tmp_path / "textbook-page.jpg"
    image_path.write_bytes(make_jpeg())
    imported = manager.import_file(image_path)
    assert imported.source_kind == "image_file"
    assert imported.source_label.startswith("Imported image · textbook-page.jpg · ")
    assert imported.width == 80
    assert imported.height == 60
    assert imported.image_path.is_file()
    assert manager.require_temp_path(imported.capture_id) == imported.image_path

    png = make_png()
    data_url = "data:image/png;base64," + base64.b64encode(png).decode("ascii")
    pasted = manager.import_data_url(data_url, source_kind="clipboard")
    assert pasted.source_kind == "clipboard"
    assert pasted.source_label.startswith("Clipboard image · ")
    dropped = manager.import_data_url(data_url, filename="../evil/page.png")
    assert dropped.source_kind == "image_file"
    assert dropped.source_label.startswith("Imported image · page.png · ")
    assert manager.import_data_url(data_url).source_kind == "image_file"

    with pytest.raises(CaptureError):
        manager.import_data_url(data_url, source_kind="screen_region")
    with pytest.raises(CaptureError):
        manager.import_data_url("data:image/png;base64,not-image")
    with pytest.raises(CaptureError):
        manager.import_file(tmp_path / "nope.png")


def test_normalize_region_clamps_and_rejects_tiny() -> None:
    assert normalize_region(10, 20, 110, 220, 1000, 800) == (10, 20, 100, 200)
    assert normalize_region(110, 220, 10, 20, 1000, 800) == (10, 20, 100, 200)
    assert normalize_region(-50, -20, 80, 90, 100, 100) == (0, 0, 80, 90)
    assert normalize_region(90, 90, 500, 500, 100, 100) == (90, 90, 10, 10)
    assert normalize_region(10, 10, 12, 20, 100, 100) is None
    assert normalize_region(10, 10, 50, 50, 0, 100) is None
    assert normalize_region(20, 20, 20, 20, 100, 100) is None


def _linux_adapter(
    *,
    tools: set[str],
    env: dict[str, str],
    tk: bool = True,
) -> LinuxCaptureAdapter:
    return LinuxCaptureAdapter(
        env=env,
        which=lambda name: f"/usr/bin/{name}" if name in tools else None,
        tk_tools_available=tk,
        runtime_dir="/nonexistent-runtime",
        x11_dir=Path("/nonexistent-x11"),
        wayland_available=bool(env.get("WAYLAND_DISPLAY")),
        x11_available=bool(env.get("DISPLAY")),
        is_wsl=False,
        wslg=False,
    )


def test_linux_capabilities_wayland_grim_slurp(tmp_path: Path) -> None:
    adapter = _linux_adapter(
        tools={"grim", "slurp"},
        env={"WAYLAND_DISPLAY": "wayland-0", "XDG_SESSION_TYPE": "wayland"},
    )
    caps = adapter.capabilities()
    assert caps.region is True
    assert caps.fullscreen is True
    assert caps.methods == ("wayland-grim", "wayland-grim-slurp")
    assert not any("XWayland" in note for note in caps.notes)


def test_linux_capabilities_x11_import_with_tk_selector() -> None:
    adapter = _linux_adapter(tools={"import"}, env={"DISPLAY": ":0"}, tk=True)
    caps = adapter.capabilities()
    assert caps.region is True
    assert caps.fullscreen is True
    assert "x11-imagemagick-import" in caps.methods
    assert "x11-imagemagick-import-tk-region" in caps.methods


def test_linux_capabilities_headless_and_missing_tools(tmp_path: Path) -> None:
    headless = _linux_adapter(tools=set(), env={})
    caps = headless.capabilities()
    assert caps.region is False
    assert caps.fullscreen is False
    assert any("No graphical display" in note for note in caps.notes)

    no_tools = _linux_adapter(tools=set(), env={"DISPLAY": ":0"})
    caps2 = no_tools.capabilities()
    assert caps2.region is False
    assert caps2.fullscreen is False
    assert any("Import image always works" in note for note in caps2.notes)


def test_linux_wayland_without_grim_falls_back_to_x11_with_note() -> None:
    adapter = _linux_adapter(
        tools={"import"},
        env={"WAYLAND_DISPLAY": "wayland-0", "DISPLAY": ":0"},
    )
    caps = adapter.capabilities()
    assert caps.region is True
    assert caps.fullscreen is True
    assert any("XWayland" in note for note in caps.notes)
    assert not any("GDK_BACKEND" in note for note in caps.notes)


def test_linux_grim_fullscreen_capture(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    png = make_png()
    calls: list[list[str]] = []

    def fake_run(command: list[str], **kwargs: Any) -> subprocess.CompletedProcess[bytes]:
        calls.append(command)
        return subprocess.CompletedProcess(command, 0, stdout=png, stderr=b"")

    monkeypatch.setattr(linux_module.subprocess, "run", fake_run)
    adapter = _linux_adapter(tools={"grim", "slurp"}, env={"WAYLAND_DISPLAY": "wayland-0"})
    raw = adapter.capture_fullscreen()
    assert calls == [["grim", "-t", "png", "-"]]
    assert raw.source_kind == "screen_full"
    assert raw.width == 64
    assert raw.method == "wayland-grim"


def test_linux_grim_region_cancel_and_success(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    png = make_png()

    def run_sequence(responses: list[subprocess.CompletedProcess[bytes]]):
        calls: list[list[str]] = []

        def fake_run(command: list[str], **kwargs: Any) -> subprocess.CompletedProcess[bytes]:
            calls.append(command)
            return responses.pop(0)

        return calls, fake_run

    calls, fake_run = run_sequence(
        [
            subprocess.CompletedProcess(["slurp"], 1, stdout=b"", stderr=b""),
        ]
    )
    monkeypatch.setattr(linux_module.subprocess, "run", fake_run)
    adapter = _linux_adapter(tools={"grim", "slurp"}, env={"WAYLAND_DISPLAY": "wayland-0"})
    assert adapter.capture_region() is None
    assert calls == [["slurp"]]

    calls, fake_run = run_sequence(
        [
            subprocess.CompletedProcess(["slurp"], 0, stdout=b"10,20 100x80\n", stderr=b""),
            subprocess.CompletedProcess(["grim"], 0, stdout=png, stderr=b""),
        ]
    )
    monkeypatch.setattr(linux_module.subprocess, "run", fake_run)
    raw = adapter.capture_region()
    assert raw is not None
    assert raw.source_kind == "screen_region"
    assert raw.method == "wayland-grim-slurp"
    assert calls == [["slurp"], ["grim", "-g", "10,20 100x80", "-t", "png", "-"]]


def test_wsl_environment_detection_and_notes() -> None:
    is_wsl, wslg = detect_wsl_environment(
        {"WSL_DISTRO_NAME": "Ubuntu", "WAYLAND_DISPLAY": "wayland-0"}
    )
    assert is_wsl is True
    assert wslg is True
    assert any("Windows-host" in note for note in wsl_capture_notes(True, True))
    assert any("WSL without WSLg" in note for note in wsl_capture_notes(True, False))
    assert wsl_capture_notes(False, False) == ()


def test_factory_creates_platform_manager(tmp_path: Path) -> None:
    store = CaptureStore(tmp_path / "captures")
    linux_manager = create_capture_manager(
        store,
        platform_name="linux",
        env={"DISPLAY": ":0"},
        which=lambda name: "/usr/bin/import" if name == "import" else None,
        tk_tools_available=True,
        display_backend="Test Linux",
    )
    assert isinstance(linux_manager._adapter, LinuxCaptureAdapter)

    windows_manager = create_capture_manager(
        store,
        platform_name="win32",
        display_backend="Windows · WebView2",
    )
    assert isinstance(windows_manager._adapter, windows_module.WindowsCaptureAdapter)

    other = create_capture_manager(store, platform_name="darwin")
    caps = other.capabilities()
    assert caps.region is False
    assert caps.fullscreen is False
    with pytest.raises(CaptureError):
        other.capture_page()


def test_windows_capabilities_reflect_platform(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    adapter = windows_module.WindowsCaptureAdapter(display_backend="Windows · WebView2")
    monkeypatch.setattr(windows_module.sys, "platform", "linux")
    caps = adapter.capabilities()
    assert caps.region is False
    assert caps.fullscreen is False
    with pytest.raises(CaptureError, match="only available on Windows"):
        adapter.capture_fullscreen()

    monkeypatch.setattr(windows_module.sys, "platform", "win32")
    monkeypatch.setattr("larpy.capture.windows.tkinter_available", lambda: True)
    caps = adapter.capabilities()
    assert caps.region is True
    assert caps.fullscreen is True
