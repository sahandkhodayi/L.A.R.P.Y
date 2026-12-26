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
    expected = Path("/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe")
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


def test_windows_capture_uses_native_screen_clipping(monkeypatch) -> None:
    windows_path = r"C:\Users\pc\AppData\Local\Temp\larpy-snapshot-test.png"
    linux_path = "/mnt/c/Users/pc/AppData/Local/Temp/larpy-snapshot-test.png"
    is_native_windows = qt_app.sys.platform == "win32"
    convert_to_wsl = not is_native_windows
    expected_path = windows_path if is_native_windows else linux_path
    calls: list[list[str]] = []

    monkeypatch.setattr(qt_app, "_find_powershell_executable", lambda: "powershell.exe")
    icon_windows_path = r"C:\repo\assets\icon.ico"
    native_icon_path = str(qt_app._asset_path("icon.ico"))

    def fake_is_file(path):
        normalized = str(path).replace("\\", "/")
        exists_as_capture = str(path) == expected_path
        return exists_as_capture or normalized.endswith("assets/icon.ico")

    monkeypatch.setattr(Path, "is_file", fake_is_file)

    def fake_run(command, **kwargs):
        calls.append(command)
        if command[:2] == ["wslpath", "-w"]:
            return qt_app.subprocess.CompletedProcess(
                command, 0, stdout=icon_windows_path + "\n", stderr=""
            )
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
            assert "Screen]::FromPoint" in script
            assert "WorkingArea" in script
            assert "SetWindowPos" in script
            assert "0x08000000" in script
            assert "0x0050" in script
            assert "Application]::DoEvents()" in script
            expected_icon = icon_windows_path if convert_to_wsl else native_icon_path
            assert expected_icon in script
            assert "TransparencyKey" not in script
            assert "CopyFromScreen" not in script
            return qt_app.subprocess.CompletedProcess(
                command, 0, stdout=windows_path + "\n", stderr=""
            )
        assert command == ["wslpath", "-u", windows_path]
        return qt_app.subprocess.CompletedProcess(command, 0, stdout=linux_path + "\n", stderr="")

    monkeypatch.setattr(qt_app.subprocess, "run", fake_run)

    assert qt_app._capture_windows_region_path(convert_to_wsl=convert_to_wsl) == expected_path
    expected_calls = 3 if convert_to_wsl else 1
    assert len(calls) == expected_calls
    if convert_to_wsl:
        assert calls[0][:2] == ["wslpath", "-w"]
        assert calls[1][0] == "powershell.exe"
        assert calls[2] == ["wslpath", "-u", windows_path]
    else:
        assert calls[0][0] == "powershell.exe"


def test_windows_region_script_is_valid_powershell_on_windows() -> None:
    if sys.platform != "win32":
        return

    source = inspect.getsource(qt_app._capture_windows_region_path)
    tree = ast.parse(source)
    script = next(
        node.value.value
        for node in ast.walk(tree)
        if isinstance(node, ast.Assign)
        and any(isinstance(target, ast.Name) and target.id == "script" for target in node.targets)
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
        return qt_app.subprocess.CompletedProcess(command, 0, stdout=windows_path + "\n", stderr="")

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

    assert qt_app._capture_windows_region_path(convert_to_wsl=True) is None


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


def test_api_key_writer_rejects_empty_or_whitespace_values(tmp_path: Path, monkeypatch) -> None:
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


def test_composer_only_sends_on_plain_enter_and_preserves_shift_enter() -> None:
    from PySide6.QtCore import QEvent
    from PySide6.QtGui import QKeyEvent

    app = qt_app.QApplication.instance() or qt_app.QApplication([])
    editor = qt_app.ComposerEdit()
    sent: list[bool] = []
    editor.send_requested.connect(lambda: sent.append(True))

    plain_enter = QKeyEvent(
        QEvent.Type.KeyPress,
        qt_app.Qt.Key.Key_Return,
        qt_app.Qt.KeyboardModifier.NoModifier,
        "\r",
    )
    editor.keyPressEvent(plain_enter)
    assert len(sent) == 1
    assert editor.toPlainText() == ""

    shifted_enter = QKeyEvent(
        QEvent.Type.KeyPress,
        qt_app.Qt.Key.Key_Return,
        qt_app.Qt.KeyboardModifier.ShiftModifier,
        "\r",
    )
    editor.keyPressEvent(shifted_enter)
    assert len(sent) == 1
    assert editor.toPlainText() == "\n"

    control_enter = QKeyEvent(
        QEvent.Type.KeyPress,
        qt_app.Qt.Key.Key_Return,
        qt_app.Qt.KeyboardModifier.ControlModifier,
        "\r",
    )
    editor.keyPressEvent(control_enter)
    assert len(sent) == 1
    assert app is not None


def test_composer_does_not_send_on_enter_key_auto_repeat() -> None:
    from PySide6.QtCore import QEvent
    from PySide6.QtGui import QKeyEvent

    app = qt_app.QApplication.instance() or qt_app.QApplication([])
    editor = qt_app.ComposerEdit()
    sent: list[bool] = []
    editor.send_requested.connect(lambda: sent.append(True))

    repeated_enter = QKeyEvent(
        QEvent.Type.KeyPress,
        qt_app.Qt.Key.Key_Return,
        qt_app.Qt.KeyboardModifier.NoModifier,
        "\r",
        True,
        1,
    )
    editor.keyPressEvent(repeated_enter)
    assert sent == []
    assert editor.toPlainText() == ""
    assert app is not None


def test_snapshot_capture_hides_qt_marker_for_windows_host_capture() -> None:
    source = inspect.getsource(qt_app.CompanionWindow._enter_capture_mode)

    assert "if host_managed:" in source
    assert "self.hide()" in source
    assert "self._capture_mini = None" in source
    assert "Wayland may recenter it" in source


def test_native_snapshot_marker_is_bottom_right_and_non_activating() -> None:
    source = inspect.getsource(qt_app._capture_windows_region_path)

    assert "Screen]::FromPoint" in source
    assert "WorkingArea" in source
    assert "$workArea.Right - $markerForm.Width - 16" in source
    assert "$workArea.Bottom - $markerForm.Height - 16" in source
    assert "0x08000000" in source
    assert "0x00000020" in source
    assert "0x0050" in source
    assert "ShowWindow($markerHandle, 4)" in source
    assert "Start-Process 'ms-screenclip:'" in source


def test_windows_snapshot_helper_defaults_to_native_windows_paths() -> None:
    source = inspect.signature(qt_app._capture_windows_region_path)
    assert source.parameters["convert_to_wsl"].default is False


def test_send_chat_returns_focus_to_composer_and_guards_startup_race() -> None:
    source = inspect.getsource(qt_app.CompanionWindow._send_chat)

    assert "self._streaming or self._turn_start_pending" in source
    assert "self._turn_start_pending = True" in source
    assert "self.composer.setFocus()" in source


def test_api_failure_after_partial_text_is_visible_in_chat() -> None:
    source = inspect.getsource(qt_app.CompanionWindow._on_backend_event)

    assert "**Request interrupted**" in source
    assert "The partial reply was not saved." in source


def test_conversation_switch_is_blocked_while_turn_start_is_pending() -> None:
    new_chat = inspect.getsource(qt_app.CompanionWindow._new_conversation)
    load_chat = inspect.getsource(qt_app.CompanionWindow._load_conversation)

    assert "self._streaming or self._turn_start_pending" in new_chat
    assert "self._streaming or self._turn_start_pending" in load_chat
    assert "WAIT FOR THE CURRENT REPLY" in new_chat
    assert "WAIT FOR THE CURRENT REPLY" in load_chat


def test_failed_api_request_restores_original_prompt_without_overwriting_new_input() -> None:
    source = inspect.getsource(qt_app.CompanionWindow._on_backend_event)

    assert "self._last_submitted_text" in source
    assert "not self.composer.toPlainText().strip()" in source
    assert "self.composer.setPlainText(self._last_submitted_text)" in source
    assert "cursor.movePosition(QTextCursor.MoveOperation.End)" in source


def test_chat_snapshot_send_uses_image_turn_and_never_appends_extracted_text() -> None:
    send_source = inspect.getsource(qt_app.CompanionWindow._send_chat)
    attachment_source = inspect.getsource(
        qt_app.CompanionWindow.chat_page_add_snapshot_attachment
    )

    assert "runtime.start_image_turn" in send_source
    assert "runtime.start_turn" in send_source
    assert "_pending_snapshot_text" not in send_source
    assert "Read text" not in attachment_source
    assert "_configure_snapshot_read_button" not in attachment_source
    assert "image itself is not uploaded" not in send_source

    image_page_source = inspect.getsource(qt_app.CompanionWindow._build_reader_page)
    assert "Run local OCR" not in image_page_source
    assert "Install OCR" not in image_page_source
    assert "Read text" not in image_page_source
