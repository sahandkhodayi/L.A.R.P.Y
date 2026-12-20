"""Tests for the command-line entry point."""

from __future__ import annotations

import os
from collections.abc import Iterator
from pathlib import Path

import pytest

from larpy import __version__
from larpy.cli import main


@pytest.fixture(autouse=True)
def isolate_larpy_environment() -> Iterator[None]:
    """Clear LARPY_* variables (including values loaded from .env files) after each test."""
    saved = {name: value for name, value in os.environ.items() if name.startswith("LARPY_")}

    def clear() -> None:
        for name in [key for key in os.environ if key.startswith("LARPY_")]:
            del os.environ[name]

    clear()
    try:
        yield
    finally:
        clear()
        os.environ.update(saved)


def test_version_flag(capsys: pytest.CaptureFixture[str]) -> None:
    with pytest.raises(SystemExit) as excinfo:
        main(["--version"])
    assert excinfo.value.code == 0
    assert __version__ in capsys.readouterr().out


def test_missing_api_key_returns_configuration_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(tmp_path)

    code = main([])

    captured = capsys.readouterr()
    assert code == 2
    assert captured.out == ""
    assert "Configuration error" in captured.err
    assert "LARPY_API_KEY" in captured.err


@pytest.mark.parametrize(
    ("name", "value", "expected"),
    [
        ("LARPY_REQUEST_TIMEOUT", "abc", "LARPY_REQUEST_TIMEOUT"),
        ("LARPY_PROVIDER", "bogus", "LARPY_PROVIDER"),
        ("LARPY_BASE_URL", "ftp://example.test/v1", "LARPY_BASE_URL"),
        ("LARPY_BASE_URL", "http://example.test/v1", "LARPY_BASE_URL"),
        ("LARPY_MODEL", "bad model", "LARPY_MODEL"),
    ],
)
def test_invalid_configuration_returns_code_2_without_leaking_key(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    name: str,
    value: str,
    expected: str,
) -> None:
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("LARPY_API_KEY", "test-secret-value")
    monkeypatch.setenv(name, value)

    code = main([])

    captured = capsys.readouterr()
    assert code == 2
    assert expected in captured.err
    assert "test-secret-value" not in captured.err + captured.out


def test_malformed_dotenv_reports_line_without_leaking_contents(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(tmp_path)
    (tmp_path / ".env").write_text("NOT A PAIR secret-dotenv-value\n", encoding="utf-8")

    code = main([])

    captured = capsys.readouterr()
    assert code == 2
    assert "line 1" in captured.err
    assert "secret-dotenv-value" not in captured.err + captured.out


def test_dotenv_is_loaded_and_storage_failure_returns_code_1(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(tmp_path)
    # Using an existing directory as the SQLite path fails only after configuration
    # succeeds, proving that the API key was loaded from .env.
    (tmp_path / ".env").write_text(
        f"LARPY_API_KEY=file-secret-key\nLARPY_DB_PATH={tmp_path}\n",
        encoding="utf-8",
    )

    code = main(["--tui"])

    captured = capsys.readouterr()
    assert code == 1
    assert "Could not open the conversation database" in captured.err
    assert captured.err.startswith("Error:")
    assert "file-secret-key" not in captured.err + captured.out


def test_storage_failure_with_environment_returns_code_1(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("LARPY_API_KEY", "test-secret-value")
    monkeypatch.setenv("LARPY_DB_PATH", str(tmp_path))

    code = main(["--tui"])

    captured = capsys.readouterr()
    assert code == 1
    assert "Could not open the conversation database" in captured.err
    assert "test-secret-value" not in captured.err + captured.out


def test_tui_flag_uses_terminal_path_and_storage_failure_returns_code_1(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("LARPY_API_KEY", "test-secret-value")
    monkeypatch.setenv("LARPY_DB_PATH", str(tmp_path))

    code = main(["--tui"])

    captured = capsys.readouterr()
    assert code == 1
    assert "Could not open the conversation database" in captured.err
    assert "test-secret-value" not in captured.err + captured.out


def test_parser_exposes_tui_and_desktop_flags() -> None:
    from larpy.cli import build_parser

    assert build_parser().parse_args(["--tui"]).tui is True
    assert build_parser().parse_args(["--desktop"]).desktop is True
    args = build_parser().parse_args([])
    assert args.tui is False
    assert args.desktop is False
    with pytest.raises(SystemExit):
        build_parser().parse_args(["--tui", "--desktop"])


@pytest.mark.parametrize("argv", [[], ["--desktop"]])
def test_headless_desktop_launch_fails_clearly_without_pretending(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    argv: list[str],
) -> None:
    import larpy.ui.desktop.platform_support as platform_support

    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("LARPY_API_KEY", "test-secret-value")
    monkeypatch.setenv("LARPY_DB_PATH", str(tmp_path / "larpy.db"))
    headless = platform_support.DesktopEnvironment(
        platform="linux",
        is_wsl=False,
        wslg=False,
        display_server="none",
        backend=None,
        backend_label="No graphical display",
        available=False,
        reason="No graphical display detected.",
        install_hint='pip install -e ".[linux-desktop]"',
        global_hotkey_supported=False,
        global_hotkey_reason="Global hotkeys are unavailable.",
        notes=(),
    )
    monkeypatch.setattr(platform_support, "probe_desktop_environment", lambda: headless)

    code = main(argv)

    captured = capsys.readouterr()
    assert code == 1
    assert "Desktop UI unavailable: No graphical display detected." in captured.err
    assert "linux-desktop" in captured.err
    assert "larpy --tui" in captured.err
    assert captured.out == ""
