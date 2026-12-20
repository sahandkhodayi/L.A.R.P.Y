"""Tests for cross-platform desktop environment detection."""

from __future__ import annotations

from pathlib import Path

from larpy.ui.desktop.platform_support import (
    DesktopEnvironment,
    detect_display_server,
    detect_is_wsl,
    probe_desktop_environment,
)


def test_detect_is_wsl_from_environment_and_proc_version() -> None:
    assert detect_is_wsl({"WSL_DISTRO_NAME": "Ubuntu"}) is True
    assert detect_is_wsl({"WSL_INTEROP": "/run/WSL/1_interop"}) is True
    assert detect_is_wsl({}, proc_version="Linux version 6.1 microsoft-standard-WSL2") is True
    assert detect_is_wsl({}, proc_version="Linux version 6.1 generic") is False


def test_display_server_detection_wayland_x11_and_headless(tmp_path: Path) -> None:
    runtime = tmp_path / "runtime"
    runtime.mkdir()
    (runtime / "wayland-0").write_text("", encoding="utf-8")
    assert detect_display_server({"WAYLAND_DISPLAY": "wayland-0"}, runtime_dir=str(runtime)) == (
        "wayland"
    )
    # A stale WAYLAND_DISPLAY without a socket is ignored.
    assert (
        detect_display_server(
            {"WAYLAND_DISPLAY": "wayland-9", "DISPLAY": ":0"},
            runtime_dir=str(runtime),
            x11_dir=tmp_path / "x11",
        )
        == "none"
    )
    x11 = tmp_path / "x11"
    x11.mkdir()
    (x11 / "X0").write_text("", encoding="utf-8")
    assert detect_display_server({"DISPLAY": ":0"}, runtime_dir=str(runtime), x11_dir=x11) == "x11"
    assert (
        detect_display_server(
            {"DISPLAY": "remote.example:10"}, runtime_dir=str(runtime), x11_dir=x11
        )
        == "x11"
    )
    assert detect_display_server({}, runtime_dir=str(runtime), x11_dir=x11) == "none"


def test_probe_windows_environment() -> None:
    env = probe_desktop_environment(
        platform_name="win32",
        env={},
        windows_available=lambda: True,
    )
    assert env.available is True
    assert env.backend == "edgechromium"
    assert env.pywebview_gui is None
    assert env.global_hotkey_supported is True
    assert "Windows" in env.backend_label
    assert env.to_dict()["desktop_backend"] == env.backend_label

    missing = probe_desktop_environment(
        platform_name="win32",
        env={},
        windows_available=lambda: False,
    )
    assert missing.available is False
    assert missing.reason is not None
    assert "WebView2" in missing.install_hint


def test_probe_linux_headless_has_useful_error(tmp_path: Path) -> None:
    env = probe_desktop_environment(
        platform_name="linux",
        env={},
        runtime_dir=str(tmp_path),
        x11_dir=tmp_path / "x11",
        proc_version="generic",
        gtk_available=lambda: True,
        qt_available=lambda: True,
    )
    assert env.available is False
    assert env.display_server == "none"
    assert env.backend is None
    assert env.reason is not None and "display" in env.reason.lower()
    assert "linux-desktop" in env.install_hint
    assert env.global_hotkey_supported is False


def test_probe_linux_prefers_gtk_then_qt(tmp_path: Path) -> None:
    x11 = tmp_path / "x11"
    x11.mkdir()
    (x11 / "X0").write_text("", encoding="utf-8")
    env = {"DISPLAY": ":0"}
    gtk = probe_desktop_environment(
        platform_name="linux",
        env=env,
        x11_dir=x11,
        proc_version="generic",
        gtk_available=lambda: True,
        qt_available=lambda: True,
    )
    assert gtk.available is True
    assert gtk.backend == "gtk"
    assert gtk.pywebview_gui == "gtk"
    assert gtk.display_server == "x11"
    assert "GTK" in gtk.backend_label
    assert gtk.global_hotkey_supported is False
    assert "Ctrl+K" in gtk.global_hotkey_reason

    qt = probe_desktop_environment(
        platform_name="linux",
        env=env,
        x11_dir=x11,
        proc_version="generic",
        gtk_available=lambda: False,
        qt_available=lambda: True,
    )
    assert qt.available is True
    assert qt.backend == "qt"
    assert qt.pywebview_gui == "qt"

    none = probe_desktop_environment(
        platform_name="linux",
        env=env,
        x11_dir=x11,
        proc_version="generic",
        gtk_available=lambda: False,
        qt_available=lambda: False,
    )
    assert none.available is False
    assert none.reason is not None and "backend" in none.reason.lower()
    assert "linux-desktop" in none.install_hint


def test_probe_linux_without_display_even_if_backend_installed_is_unavailable(
    tmp_path: Path,
) -> None:
    env = probe_desktop_environment(
        platform_name="linux",
        env={},
        runtime_dir=str(tmp_path),
        x11_dir=tmp_path / "x11",
        proc_version="generic",
        gtk_available=lambda: True,
        qt_available=lambda: True,
    )
    assert env.available is False
    assert env.backend is None
    assert env.display_server == "none"


def test_probe_wslg_wayland_sets_notes_and_no_global_hotkey(tmp_path: Path) -> None:
    runtime = tmp_path / "runtime"
    runtime.mkdir()
    (runtime / "wayland-0").write_text("", encoding="utf-8")
    env = probe_desktop_environment(
        platform_name="linux",
        env={
            "WSL_DISTRO_NAME": "Ubuntu-24.04",
            "WAYLAND_DISPLAY": "wayland-0",
            "DISPLAY": ":0",
            "XDG_RUNTIME_DIR": str(runtime),
        },
        runtime_dir=str(runtime),
        x11_dir=tmp_path / "x11",
        proc_version="microsoft-standard-wsl2",
        gtk_available=lambda: False,
        qt_available=lambda: True,
        wslg_mount=tmp_path / "no-wslg-dir",
    )
    assert env.available is True
    assert env.is_wsl is True
    assert env.wslg is True
    assert env.environment_label == "WSLg"
    assert env.backend == "qt"
    assert env.backend_label == "WSLg · Qt + QtWebEngine"
    assert env.global_hotkey_supported is False
    assert "Wayland" in env.global_hotkey_reason
    assert any("Windows-host" in note for note in env.notes)
    data = env.to_dict()
    assert data["is_wsl"] is True
    assert data["wslg"] is True
    assert data["desktop_backend"] == "WSLg · Qt + QtWebEngine"


def test_probe_maps_desktop_environment_to_pywebview_gui() -> None:
    env = DesktopEnvironment(
        platform="linux",
        is_wsl=False,
        wslg=False,
        display_server="x11",
        backend="gtk",
        backend_label="Linux · GTK + WebKit2",
        available=True,
        reason=None,
        install_hint="",
        global_hotkey_supported=False,
        global_hotkey_reason="",
        notes=(),
    )
    assert env.pywebview_gui == "gtk"
