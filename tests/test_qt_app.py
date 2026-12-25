"""Tests for the native Qt companion startup and local credential setup."""

from __future__ import annotations

import ast
import base64
import inspect
import subprocess
import sys
from pathlib import Path

from larpy.ui.qt import app as qt_app


def test_powershell_lookup_uses_windows_system_path_when_not_on_wsl_path(
    monkeypatch,
) -> None:
    expected = Path(
        "/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe"
    )
    monkeypatch.setattr(qt_app.shutil, "which", lambda _name: None)
    monkeypatch.setattr(Path, "is_file", lambda self: self == expected)

    assert qt_app._find_powershell_executable() == str(expected)


def test_powershell_lookup_explains_how_to_enable_wsl_interop(monkeypatch) -> None:
    monkeypatch.setattr(qt_app.shutil, "which", lambda _name: None)
    monkeypatch.setattr(Path, "is_file", lambda _self: False)

    try:
        qt_app._find_powershell_executable()
    except FileNotFoundError as exc:
        assert "appendWindowsPath=true" in str(exc)
        assert "wsl --shutdown" in str(exc)
    else:
        raise AssertionError("Missing PowerShell should produce a useful WSL hint.")


def test_windows_capture_uses_native_screen_clipping(
    monkeypatch
) -> None:
    windows_path = r"C:\Users\pc\AppData\Local\Temp\larpy-snapshot-test.png"
    linux_path = "/mnt/c/Users/pc/AppData/Local/Temp/larpy-snapshot-test.png"
    calls: list[list[str]] = []

    monkeypatch.setattr(qt_app, "_find_powershell_executable", lambda: "powershell.exe")
    monkeypatch.setattr(Path, "is_file", lambda self: str(self) == linux_path)

    def fake_run(command, **kwargs):
        calls.append(command)
        if command[0] == "powershell.exe":
            assert "-STA" in command
            assert kwargs["timeout"] == 135
            script = command[-1]
            assert "Start-Process 'ms-screenclip:'" in script
            assert "GetClipboardSequenceNumber" in script
            assert "GetAsyncKeyState(0x1B)" in script
            assert "[Windows.Forms.Clipboard]::GetImage()" in script
            assert "Get-Process -Name 'ScreenClippingHost'" in script
            assert "CANCELLED" in script
            assert "TransparencyKey" not in script
            assert "CopyFromScreen" not in script
            return qt_app.subprocess.CompletedProcess(
                command, 0, stdout=windows_path + "\n", stderr=""
            )
        assert command == ["wslpath", "-u", windows_path]
        return qt_app.subprocess.CompletedProcess(
            command, 0, stdout=linux_path + "\n", stderr=""
        )

    monkeypatch.setattr(qt_app.subprocess, "run", fake_run)

    assert qt_app._capture_windows_region_path() == linux_path
    assert len(calls) == 2




def test_windows_region_script_is_valid_powershell_on_windows() -> None:
    if sys.platform != "win32":
        return

    source = inspect.getsource(qt_app._capture_windows_region_path)
    tree = ast.parse(source)
    script = next(
        node.value.value
        for node in ast.walk(tree)
        if isinstance(node, ast.Assign)
        and any(
            isinstance(target, ast.Name) and target.id == "script"
            for target in node.targets
        )
        and isinstance(node.value, ast.Constant)
        and isinstance(node.value.value, str)
    )
    encoded = base64.b64encode(script.encode("utf-8")).decode("ascii")
    command = (
        "$source = [System.Text.Encoding]::UTF8.GetString("
        f"[System.Convert]::FromBase64String('{encoded}')); "
        "$tokens = $null; $parseErrors = $null; "
        "[System.Management.Automation.Language.Parser]::ParseInput("
        "$source, [ref]$tokens, [ref]$parseErrors) | Out-Null; "
        "if ($parseErrors.Count -gt 0) { "
        "$parseErrors | ForEach-Object { [Console]::Error.WriteLine($_.Message) }; "
        "exit 1 }"
    )
    result = subprocess.run(
        [
            "powershell.exe",
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            command,
        ],
        capture_output=True,
        text=True,
        timeout=20,
        check=False,
    )
    assert result.returncode == 0, result.stderr or result.stdout



def test_cpu_ocr_installer_targets_the_interpreter_running_larpy(
    monkeypatch,
) -> None:
    if qt_app.os.name != "posix":
        return

    expected_python = "/tmp/larpy-venv/bin/python"
    calls: list[tuple[list[str], dict[str, object]]] = []

    monkeypatch.setattr(qt_app.sys, "executable", expected_python)

    def fake_run(command, **kwargs):
        calls.append((command, kwargs))
        return qt_app.subprocess.CompletedProcess(
            command, 0, stdout="CPU-only PyTorch confirmed.\\n", stderr=""
        )

    monkeypatch.setattr(qt_app.subprocess, "run", fake_run)

    result = qt_app._install_ocr_cpu()

    assert result["python"] == expected_python
    assert len(calls) == 1
    command, kwargs = calls[0]
    assert command[0] == "bash"
    assert command[-1].endswith("scripts/install-ocr-cpu.sh")
    assert kwargs["env"]["PYTHON"] == expected_python
    assert kwargs["cwd"].name == "L.A.R.P.Y"


def test_native_windows_snapshot_keeps_the_windows_image_path(monkeypatch) -> None:
    windows_path = r"C:\Users\pc\AppData\Local\Temp\larpy-snapshot-native.png"
    calls: list[list[str]] = []

    monkeypatch.setattr(qt_app, "_find_powershell_executable", lambda: "powershell.exe")
    monkeypatch.setattr(Path, "is_file", lambda self: str(self) == windows_path)

    def fake_run(command, **kwargs):
        calls.append(command)
        assert command[0] == "powershell.exe"
        assert "-STA" in command
        return qt_app.subprocess.CompletedProcess(
            command, 0, stdout=windows_path + "\n", stderr=""
        )

    monkeypatch.setattr(qt_app.subprocess, "run", fake_run)

    assert qt_app._capture_windows_region_path(convert_to_wsl=False) == windows_path
    assert len(calls) == 1


def test_wsl_snapshot_capture_escape_is_a_clean_cancel(monkeypatch) -> None:
    monkeypatch.setattr(qt_app, "_find_powershell_executable", lambda: "powershell.exe")
    monkeypatch.setattr(
        qt_app.subprocess,
        "run",
        lambda command, **kwargs: qt_app.subprocess.CompletedProcess(
            command, 0, stdout="CANCELLED\n", stderr=""
        ),
    )

    assert qt_app._capture_windows_region_path() is None



def test_api_key_is_saved_without_exposing_or_overwriting_other_settings(
    tmp_path: Path, monkeypatch
) -> None:
    config = tmp_path / ".larpy" / ".env"
    config.parent.mkdir(parents=True)
    config.write_text("LARPY_MODEL=custom/model\nOTHER_SETTING=keep-me\n", encoding="utf-8")
    monkeypatch.setattr(qt_app, "_user_env_path", lambda: config)

    saved = qt_app._write_user_api_key("tokenrouter-test-key")

    assert saved == config
    lines = config.read_text(encoding="utf-8").splitlines()
    assert "LARPY_API_KEY=tokenrouter-test-key" in lines
    assert "LARPY_MODEL=custom/model" in lines
    assert "OTHER_SETTING=keep-me" in lines
    assert sum(line.startswith("LARPY_API_KEY=") for line in lines) == 1


def test_api_key_writer_rejects_empty_or_whitespace_values(
    tmp_path: Path, monkeypatch
) -> None:
    config = tmp_path / ".larpy" / ".env"
    monkeypatch.setattr(qt_app, "_user_env_path", lambda: config)

    for candidate in ("", "has spaces", "contains\nnewline"):
        try:
            qt_app._write_user_api_key(candidate)
        except ValueError:
            pass
        else:
            raise AssertionError("Invalid API key input should be rejected.")
    assert not config.exists()


def test_runtime_factory_uses_the_configured_tokenrouter_settings(tmp_path: Path) -> None:
    settings = qt_app.Settings(
        api_key="unit-test-token",
        db_path=tmp_path / "larpy.db",
    )

    runtime = qt_app._build_runtime(settings)
    assert runtime.info.base_url == "https://api.tokenrouter.com/v1"
    assert runtime.info.model == "deepseek/deepseek-v4.1-flash-1214-free"
    assert runtime.info.credentials_configured is True
    runtime.shutdown()



def test_snapshot_mini_window_is_compact_and_does_not_take_focus() -> None:
    import os

    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
    app = qt_app.QApplication.instance() or qt_app.QApplication([])
    mini = qt_app.CaptureMiniWindow(qt_app.QIcon())

    assert mini.width() == 60
    assert mini.height() == 60
    assert mini.windowFlags() & qt_app.Qt.WindowType.WindowDoesNotAcceptFocus
    assert mini.testAttribute(qt_app.Qt.WidgetAttribute.WA_ShowWithoutActivating)

    mini.close()
    assert app is not None



def test_capture_restore_reapplies_geometry_without_delayed_reset() -> None:
    source = inspect.getsource(qt_app.CompanionWindow._restore_after_capture)

    assert "saved_geometry = self._capture_geometry" in source
    assert "self.setGeometry(saved_geometry)" in source
    assert "QTimer.singleShot" not in source
