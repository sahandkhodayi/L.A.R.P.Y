"""Tests for the native Qt companion startup and local credential setup."""

from __future__ import annotations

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


def test_wsl_snapshot_capture_waits_in_one_sta_powershell_process(
    tmp_path: Path, monkeypatch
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
            assert kwargs["timeout"] == 85
            script = command[-1]
            assert "Start-Process 'ms-screenclip:'" in script
            assert "GetClipboardSequenceNumber" in script
            assert "while (" in script
            return qt_app.subprocess.CompletedProcess(
                command, 0, stdout=windows_path + "\n", stderr=""
            )
        assert command == ["wslpath", "-u", windows_path]
        return qt_app.subprocess.CompletedProcess(
            command, 0, stdout=linux_path + "\n", stderr=""
        )

    monkeypatch.setattr(qt_app.subprocess, "run", fake_run)

    assert qt_app._capture_wsl_snapshot_path() == linux_path
    assert len(calls) == 2


def test_wsl_snapshot_capture_reports_cancelled_or_missing_crop(monkeypatch) -> None:
    monkeypatch.setattr(qt_app, "_find_powershell_executable", lambda: "powershell.exe")
    monkeypatch.setattr(
        qt_app.subprocess,
        "run",
        lambda command, **kwargs: qt_app.subprocess.CompletedProcess(
            command, 124, stdout="", stderr=""
        ),
    )

    try:
        qt_app._capture_wsl_snapshot_path()
    except RuntimeError as exc:
        assert "No screenshot was received" in str(exc)
    else:
        raise AssertionError("A missing screenshot should be reported to the user.")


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
