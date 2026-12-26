"""Native PySide6 desktop companion for L.A.R.P.Y.

The UI is composed entirely of Qt widgets. It does not embed a browser, WebView,
JavaScript frontend, or remote UI. The existing Python services remain the
source of truth for provider calls, local storage, capture, and OCR.
"""

from __future__ import annotations

import base64
import contextlib
import os
import shutil
import subprocess
import sys
import traceback
from collections.abc import Callable
from dataclasses import replace
from pathlib import Path
from typing import Any

from PySide6.QtCore import QObject, QPoint, QRunnable, QSize, Qt, QThreadPool, QTimer, Signal
from PySide6.QtGui import QIcon, QPixmap, QTextCursor
from PySide6.QtWidgets import (
    QApplication,
    QDialog,
    QFileDialog,
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMenu,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QScrollArea,
    QSizeGrip,
    QSizePolicy,
    QStackedWidget,
    QTextBrowser,
    QVBoxLayout,
    QWidget,
)

from larpy import __version__
from larpy.capture import CaptureStore, create_capture_manager
from larpy.capture.wsl import detect_wsl_environment
from larpy.config import Settings, load_env_file
from larpy.conversation.service import ConversationService
from larpy.errors import ConfigError, LarpyError
from larpy.extraction.ocr import OcrService, create_ocr_service
from larpy.providers import create_provider
from larpy.reader import ReaderService
from larpy.storage.sqlite import SQLiteConversationStore
from larpy.ui.desktop.controller import DesktopRuntime, RuntimeInfo

PALETTE = {
    "bg": "#09090d",
    "surface": "#111119",
    "surface_2": "#171622",
    "surface_3": "#211c2b",
    "line": "#30283e",
    "text": "#f4f0ff",
    "muted": "#a29bb4",
    "soft": "#d2cbe0",
    "accent": "#a78bfa",
    "accent_ink": "#140e20",
    "orange": "#d6a0e8",
    "danger": "#ef8298",
}

APP_STYLE = """
* { font-family: "Segoe UI", "Inter", sans-serif; }
QWidget { color: #e9e5f1; font-size: 13px; }
QFrame#shell {
    background: #0b0b0f;
    border: 1px solid #292631;
    border-radius: 16px;
}
QFrame#topbar { background: transparent; border: 0; }
QLabel { background: transparent; }
QLabel#brand {
    color: #f2eef8;
    font-size: 13px;
    font-weight: 800;
    letter-spacing: 1.4px;
}
QLabel#status {
    color: #a99ac8;
    background: transparent;
    font-size: 10px;
    font-weight: 750;
}
QLabel#muted { color: #9993a8; }
QLabel#small { color: #90899f; font-size: 10px; }
QLabel#section-title {
    color: #c5bdd4;
    font-size: 10px;
    font-weight: 750;
    letter-spacing: 1.2px;
}
QPushButton {
    color: #e6e1ee;
    background: #17151d;
    border: 1px solid #302b3a;
    border-radius: 9px;
    padding: 8px 11px;
    font-weight: 600;
}
QPushButton:hover { background: #211d2b; border-color: #514466; }
QPushButton:pressed { background: #100e15; }
QPushButton:disabled {
    color: #6d6877;
    background: #121117;
    border-color: #25212c;
}
QPushButton#primary {
    color: #140f1d;
    background: #b6a0e8;
    border: 1px solid #b6a0e8;
    font-weight: 750;
}
QPushButton#primary:hover {
    background: #c7b5f0;
    border-color: #c7b5f0;
}
QPushButton#quiet {
    color: #bdb5ce;
    background: transparent;
    border-color: transparent;
}
QPushButton#quiet:hover {
    color: #f2eef8;
    background: #1d1926;
    border-color: #302b3a;
}
QPushButton#window-control {
    color: #968da4;
    background: transparent;
    border: 0;
    border-radius: 7px;
    min-width: 25px;
    max-width: 25px;
    min-height: 24px;
    max-height: 24px;
    padding: 0;
}
QPushButton#window-control:hover {
    color: #f2eef8;
    background: #211d2b;
}
QPushButton#close-control:hover { color: #fff; background: #642c43; }
QPushButton#quick-prompt {
    color: #c7bddb;
    background: #131119;
    border: 1px solid #302b3a;
    border-radius: 9px;
    padding: 8px 10px;
    font-size: 11px;
    font-weight: 600;
}
QPushButton#quick-prompt:hover {
    color: #f2eef8;
    background: #211c2b;
    border-color: #665581;
}
QLineEdit, QPlainTextEdit {
    color: #eeeaf5;
    background: #111017;
    border: 1px solid #302b3a;
    border-radius: 10px;
    padding: 9px;
    selection-background-color: #665581;
}
QLineEdit:focus, QPlainTextEdit:focus { border-color: #8774ad; }
QTextBrowser { color: #e9e5f1; background: transparent; border: 0; padding: 0; }
QScrollArea { background: #0b0b0f; border: 0; }
QScrollArea QWidget#chatMessages { background: #0b0b0f; }
QScrollBar:vertical { width: 6px; background: transparent; margin: 3px; }
QScrollBar::handle:vertical {
    background: #393244;
    border-radius: 3px;
    min-height: 24px;
}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QFrame#card { background: #111017; border: 1px solid #302b3a; border-radius: 13px; }
QFrame#message-user { background: #211a2d; border: 1px solid #3b304e; border-radius: 12px; }
QFrame#message-assistant { background: #121117; border: 1px solid #2b2733; border-radius: 12px; }
QFrame#empty-state { background: transparent; border: 0; }
QFrame#preview { background: #111017; border: 1px dashed #514663; border-radius: 12px; }
QMenu { color: #e9e5f1; background: #15121c; border: 1px solid #393244; padding: 5px; }
QMenu::item { padding: 7px 22px 7px 10px; border-radius: 6px; }
QMenu::item:selected { background: #30263d; }
QToolTip { color: #f2eef8; background: #211c2b; border: 1px solid #514663; padding: 5px; }
QMessageBox { background: #111017; color: #e9e5f1; }
QMessageBox QLabel { color: #e9e5f1; min-width: 340px; }
QMessageBox QPushButton {
    color: #e9e5f1;
    background: #211c2b;
    border: 1px solid #514663;
    border-radius: 8px;
    padding: 7px 16px;
    min-width: 70px;
}
"""


def _asset_path(name: str) -> Path:
    frozen_root = getattr(sys, "_MEIPASS", None)
    if frozen_root:
        candidate = Path(frozen_root) / "assets" / name
        if candidate.exists():
            return candidate
    return Path(__file__).resolve().parents[4] / "assets" / name


def _user_env_path() -> Path:
    return Path.home() / ".larpy" / ".env"


def _record_exception(context: str, exc: BaseException) -> str:
    """Persist a full traceback and return a useful, user-facing error summary."""
    detail = str(exc).strip() or "(no error message supplied)"
    summary = f"{type(exc).__name__}: {detail}"
    log_path = Path.home() / ".larpy" / "logs" / "larpy.log"
    formatted = "".join(traceback.format_exception(type(exc), exc, exc.__traceback__))
    try:
        log_path.parent.mkdir(parents=True, exist_ok=True)
        with log_path.open("a", encoding="utf-8") as log_file:
            log_file.write(f"\n--- {context}: {summary} ---\n")
            log_file.write(formatted)
            if not formatted.endswith("\n"):
                log_file.write("\n")
        return f"{summary}\n\nFull traceback saved to:\n{log_path}"
    except OSError as log_error:
        print(f"{context}: {summary}", file=sys.stderr)
        print(formatted, file=sys.stderr)
        print(f"Could not write the error log: {log_error}", file=sys.stderr)
        return (
            f"{summary}\n\nThe full traceback could not be saved; run L.A.R.P.Y. from a terminal."
        )


def _write_user_api_key(api_key: str) -> Path:
    key = api_key.strip()
    if not key or any(ch.isspace() for ch in key):
        raise ValueError("The API key must be non-empty and contain no whitespace.")
    path = _user_env_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    lines: list[str] = []
    if path.exists():
        lines = [
            line
            for line in path.read_text(encoding="utf-8").splitlines()
            if not line.lstrip().startswith("LARPY_API_KEY=")
        ]
    lines.append(f"LARPY_API_KEY={key}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    if os.name == "posix":
        path.chmod(0o600)
    return path


def _load_user_environment() -> None:
    load_env_file(Path.cwd() / ".env")
    load_env_file(_user_env_path())


def _find_powershell_executable() -> str:
    """Find Windows PowerShell even when WSL did not append Windows PATH."""
    for name in ("powershell.exe", "pwsh.exe"):
        discovered = shutil.which(name)
        if discovered:
            return discovered

    candidates = (
        Path("/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe"),
        Path("/mnt/c/Windows/SysWOW64/WindowsPowerShell/v1.0/powershell.exe"),
        Path("/mnt/c/Program Files/PowerShell/7/pwsh.exe"),
    )
    for candidate in candidates:
        if candidate.is_file():
            return str(candidate)

    raise FileNotFoundError(
        "L.A.R.P.Y. could not locate Windows PowerShell. In WSL, check that "
        "/etc/wsl.conf contains [interop], enabled=true and "
        "appendWindowsPath=true, then run 'wsl --shutdown' from Windows."
    )


def _capture_windows_region_path(convert_to_wsl: bool = False) -> str | None:
    """Use Windows Snipping Tool and return its selected image path.

    The WSLg Qt window is hidden by the caller. A tiny, non-activating Win32
    marker is placed in the bottom-right of the monitor under the pointer, so
    Wayland cannot recenter it. Windows owns the actual selection UI.
    """
    executable = _find_powershell_executable()

    marker_icon_path = _asset_path("icon.ico")
    if not marker_icon_path.is_file():
        marker_icon_path = _asset_path("icon.png")
    windows_marker_icon = ""
    if marker_icon_path.is_file():
        if convert_to_wsl:
            try:
                converted_icon = subprocess.run(
                    ["wslpath", "-w", str(marker_icon_path)],
                    capture_output=True,
                    text=True,
                    timeout=10,
                    check=True,
                )
                windows_marker_icon = converted_icon.stdout.strip()
            except (OSError, subprocess.SubprocessError):
                # The marker falls back to a letter if the app icon is unavailable.
                windows_marker_icon = ""
        else:
            windows_marker_icon = str(marker_icon_path)

    if windows_marker_icon:
        marker_icon_literal = "'" + windows_marker_icon.replace("'", "''") + "'"
    else:
        marker_icon_literal = "$null"
    script = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LarpyClipboardSequence {
    [DllImport("user32.dll")]
    public static extern uint GetClipboardSequenceNumber();

    [DllImport("user32.dll")]
    public static extern short GetAsyncKeyState(int virtualKey);

    [DllImport("user32.dll", EntryPoint = "ShowWindow", SetLastError = true)]
    public static extern bool ShowWindow(IntPtr window, int command);

    [DllImport("user32.dll", EntryPoint = "SetWindowPos", SetLastError = true)]
    public static extern bool SetWindowPos(
        IntPtr window, IntPtr insertAfter, int x, int y, int width, int height, uint flags
    );

    [DllImport("user32.dll", EntryPoint = "GetWindowLongW", SetLastError = true)]
    public static extern int GetWindowLong(IntPtr window, int index);

    [DllImport("user32.dll", EntryPoint = "SetWindowLongW", SetLastError = true)]
    public static extern int SetWindowLong(IntPtr window, int index, int value);
}
'@

$LARPY_MARKER_ICON = $null

function Invoke-LarpyCapture {
$markerForm = $null
$markerImage = $null
try {
    # This marker is a real Windows top-level window, not a WSLg/Wayland
    # surface. WS_EX_NOACTIVATE + SWP_NOACTIVATE keep it out of the way.
    $markerForm = New-Object Windows.Forms.Form
    $markerForm.FormBorderStyle = [Windows.Forms.FormBorderStyle]::None
    $markerForm.StartPosition = [Windows.Forms.FormStartPosition]::Manual
    $markerForm.Size = New-Object Drawing.Size(60, 60)
    $markerForm.BackColor = [Drawing.Color]::FromArgb(15, 13, 22)
    $markerForm.ForeColor = [Drawing.Color]::FromArgb(231, 220, 255)
    $markerForm.ShowInTaskbar = $false
    $markerForm.TopMost = $true
    $markerForm.Opacity = 0.96
    $markerForm.Padding = New-Object Windows.Forms.Padding(6)
    $markerForm.Text = ''

    $picture = New-Object Windows.Forms.PictureBox
    $picture.Dock = [Windows.Forms.DockStyle]::Fill
    $picture.SizeMode = [Windows.Forms.PictureBoxSizeMode]::Zoom
    $picture.BackColor = $markerForm.BackColor
    if ($null -ne $LARPY_MARKER_ICON -and [IO.File]::Exists($LARPY_MARKER_ICON)) {
        try {
            if ([IO.Path]::GetExtension($LARPY_MARKER_ICON).ToLowerInvariant() -eq '.ico') {
                $markerIcon = [Drawing.Icon]::ExtractAssociatedIcon($LARPY_MARKER_ICON)
                if ($null -ne $markerIcon) {
                    $markerImage = $markerIcon.ToBitmap()
                    $markerIcon.Dispose()
                }
            } else {
                $markerImage = [Drawing.Image]::FromFile($LARPY_MARKER_ICON)
            }
        } catch {
            $markerImage = $null
        }
    }
    if ($null -ne $markerImage) {
        $picture.Image = $markerImage
        $markerForm.Controls.Add($picture)
    } else {
        $letter = New-Object Windows.Forms.Label
        $letter.Dock = [Windows.Forms.DockStyle]::Fill
        $letter.Text = 'L'
        $letter.TextAlign = [Drawing.ContentAlignment]::MiddleCenter
        $letter.Font = New-Object Drawing.Font('Segoe UI', 22, [Drawing.FontStyle]::Bold)
        $letter.ForeColor = $markerForm.ForeColor
        $letter.BackColor = $markerForm.BackColor
        $markerForm.Controls.Add($letter)
    }

    $markerShape = New-Object Drawing.Drawing2D.GraphicsPath
    $markerShape.AddEllipse(0, 0, 60, 60)
    $markerForm.Region = New-Object Drawing.Region($markerShape)
    $markerShape.Dispose()

    # Place on the monitor containing the cursor, inside its usable work area.
    $targetScreen = [Windows.Forms.Screen]::FromPoint([Windows.Forms.Cursor]::Position)
    $workArea = $targetScreen.WorkingArea
    $markerX = $workArea.Right - $markerForm.Width - 16
    $markerY = $workArea.Bottom - $markerForm.Height - 16
    $markerForm.Location = New-Object Drawing.Point($markerX, $markerY)

    $markerForm.CreateControl()
    $markerHandle = $markerForm.Handle
    $extendedStyle = [LarpyClipboardSequence]::GetWindowLong($markerHandle, -20)
    $extendedStyle = $extendedStyle -bor 0x08000000 -bor 0x00000080 -bor 0x00000020
    [LarpyClipboardSequence]::SetWindowLong($markerHandle, -20, $extendedStyle) | Out-Null
    [LarpyClipboardSequence]::SetWindowPos(
        $markerHandle, [IntPtr](-1), $markerX, $markerY,
        $markerForm.Width, $markerForm.Height, 0x0050
    ) | Out-Null
    [LarpyClipboardSequence]::ShowWindow($markerHandle, 4) | Out-Null
    [Windows.Forms.Application]::DoEvents()

    $before = [LarpyClipboardSequence]::GetClipboardSequenceNumber()
    Start-Process 'ms-screenclip:'
    $startedAt = [DateTime]::UtcNow
    $startupDeadline = $startedAt.AddSeconds(15)
    $deadline = $startedAt.AddSeconds(120)
    $hostSeen = $false
    $hostClosedAt = $null
    $clipboardChangedAt = $null

    while ([DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 100
        [Windows.Forms.Application]::DoEvents()

        if (
            $hostSeen -and
            (([LarpyClipboardSequence]::GetAsyncKeyState(0x1B) -band 0x8000) -ne 0)
        ) {
            return 'CANCELLED'
        }

        $current = [LarpyClipboardSequence]::GetClipboardSequenceNumber()
        if ($current -ne $before) {
            if ($null -eq $clipboardChangedAt) {
                $clipboardChangedAt = [DateTime]::UtcNow
            }
            try {
                $image = [Windows.Forms.Clipboard]::GetImage()
                if ($null -ne $image) {
                    $path = Join-Path $env:TEMP (
                        'larpy-snapshot-' + [Guid]::NewGuid().ToString('N') + '.png'
                    )
                    $image.Save($path, [Drawing.Imaging.ImageFormat]::Png)
                    $image.Dispose()
                    return $path
                }
            } catch {
                # Clipboard image formats can be delayed-rendered by Windows; retry.
            }
            if ([DateTime]::UtcNow -gt $clipboardChangedAt.AddSeconds(10)) {
                return 'CANCELLED'
            }
        }

        $clipHosts = @(Get-Process -Name 'ScreenClippingHost' -ErrorAction SilentlyContinue)
        if ($clipHosts.Count -gt 0) {
            $hostSeen = $true
            $hostClosedAt = $null
        } elseif ($hostSeen) {
            if ($null -eq $hostClosedAt) {
                $hostClosedAt = [DateTime]::UtcNow
            } elseif ([DateTime]::UtcNow -gt $hostClosedAt.AddSeconds(1.5)) {
                # Windows closed the selector without placing an image on the clipboard.
                return 'CANCELLED'
            }
        } elseif ([DateTime]::UtcNow -gt $startupDeadline) {
            throw 'Windows Snipping Tool did not start its screen-clipping selector.'
        }
    }

    return 'TIMED_OUT'
} finally {
    if ($null -ne $markerForm) {
        $markerForm.Close()
        $markerForm.Dispose()
    }
    if ($null -ne $markerImage) {
        $markerImage.Dispose()
    }
}
}

$captureResult = Invoke-LarpyCapture
if ($captureResult -eq 'CANCELLED') {
    [Console]::WriteLine('CANCELLED')
    exit 0
}
if ($captureResult -eq 'TIMED_OUT') {
    [Console]::Error.WriteLine('Windows screen clipping timed out.')
    exit 124
}
[Console]::WriteLine([string]$captureResult)

"""
    script = script.replace(
        "$LARPY_MARKER_ICON = $null",
        f"$LARPY_MARKER_ICON = {marker_icon_literal}",
    )
    try:
        result = subprocess.run(
            [
                executable,
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-STA",
                "-Command",
                script,
            ],
            capture_output=True,
            text=True,
            timeout=135,
            check=False,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(
            "Windows screen clipping timed out. L.A.R.P.Y. will return; try Snapshot again."
        ) from exc
    except OSError as exc:
        raise RuntimeError(
            "L.A.R.P.Y. could not start Windows Snipping Tool. Check Windows process interop."
        ) from exc

    if result.returncode == 124:
        raise RuntimeError("Windows screen clipping timed out. L.A.R.P.Y. has been restored.")
    if result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(f"Windows Snipping Tool failed (exit {result.returncode}). {detail}")

    windows_path = next(
        (line.strip() for line in reversed(result.stdout.splitlines()) if line.strip()),
        "",
    )
    if windows_path == "CANCELLED":
        return None
    if not windows_path:
        raise RuntimeError("Snipping Tool closed without returning an image. Try Snapshot again.")

    if not convert_to_wsl:
        if not Path(windows_path).is_file():
            raise RuntimeError(
                "Windows returned a screenshot path, but the captured image is missing."
            )
        return windows_path

    try:
        converted = subprocess.run(
            ["wslpath", "-u", windows_path],
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        raise RuntimeError(f"Could not convert the Windows screenshot path: {exc}") from exc

    image_path = converted.stdout.strip()
    if not image_path or not Path(image_path).is_file():
        raise RuntimeError(
            "Windows returned a screenshot path, but WSL cannot access the saved image."
        )
    return image_path


def _build_runtime(settings: Settings) -> DesktopRuntime:
    info = RuntimeInfo(
        provider=settings.provider,
        base_url=settings.base_url,
        model=settings.model,
        request_timeout=settings.request_timeout,
        db_path=str(settings.db_path),
        hotkey=settings.hotkey,
        system_prompt_enabled=bool(settings.system_prompt),
        app_version=__version__,
        credentials_configured=bool(settings.api_key),
    )
    capture_store = CaptureStore(settings.db_path.expanduser().parent / "captures")
    capture_manager = create_capture_manager(capture_store)
    ocr_service: OcrService = create_ocr_service()

    def service_factory() -> tuple[ConversationService, Callable[[], None]]:
        store = SQLiteConversationStore(settings.db_path)
        try:
            provider = create_provider(settings)
        except Exception:
            store.close()
            raise
        service = ConversationService(
            store=store,
            provider=provider,
            model=settings.model,
            system_prompt=settings.system_prompt,
        )
        return service, store.close

    def reader_factory(service: ConversationService) -> ReaderService:
        return ReaderService(
            store=service.store,
            capture_manager=capture_manager,
            ocr_service=ocr_service,
        )

    return DesktopRuntime(
        service_factory=service_factory,
        info=info,
        reader_factory=reader_factory,
        transcriber=None,
    )


def _install_ocr_cpu() -> dict[str, str]:
    """Install CPU-only OCR into the exact interpreter running this app."""
    project_root = Path(__file__).resolve().parents[4]
    if not (project_root / "pyproject.toml").is_file():
        raise RuntimeError(
            "The source project is not available beside this app. "
            "Run bash scripts/install-ocr-cpu.sh from the L.A.R.P.Y. repository "
            "after activating the same Python environment used to launch the app."
        )

    environment = os.environ.copy()
    environment["PYTHON"] = sys.executable
    logs: list[str] = []

    if os.name == "posix":
        script = project_root / "scripts" / "install-ocr-cpu.sh"
        if not script.is_file():
            raise RuntimeError(f"The CPU OCR installer is missing: {script}")
        commands = [["bash", str(script)]]
    elif sys.platform == "win32":
        commands = [
            [sys.executable, "-m", "pip", "install", "--upgrade", "pip"],
            [
                sys.executable,
                "-m",
                "pip",
                "install",
                "--index-url",
                "https://download.pytorch.org/whl/cpu",
                "torch",
                "torchvision",
            ],
            [sys.executable, "-m", "pip", "install", "-e", ".[ocr]"],
            [
                sys.executable,
                "-c",
                "from transformers.utils import is_tf_available; "
                "from pix2text import Pix2Text; "
                "print('Pix2Text and Transformers imports OK', is_tf_available())",
            ],
        ]
    else:
        raise RuntimeError(
            "The one-click CPU OCR installer currently supports Windows and Linux/WSL."
        )

    for command in commands:
        result = subprocess.run(
            command,
            cwd=project_root,
            env=environment,
            capture_output=True,
            text=True,
            timeout=1800,
            check=False,
        )
        output = "\n".join(part for part in (result.stdout, result.stderr) if part).strip()
        if output:
            logs.extend(output.splitlines()[-30:])
        if result.returncode != 0:
            tail = "\n".join(logs[-35:]) or "(installer produced no output)"
            raise RuntimeError(f"CPU OCR installation failed (exit {result.returncode}).\n\n{tail}")

    return {"python": sys.executable, "output": "\n".join(logs[-12:])}


class WorkerSignals(QObject):
    succeeded = Signal(str, object)
    failed = Signal(str, str)
    finished = Signal(str)


class FunctionWorker(QRunnable):
    def __init__(self, name: str, function: Callable[[], Any]) -> None:
        super().__init__()
        self.name = name
        self.function = function
        self.signals = WorkerSignals()

    def run(self) -> None:
        try:
            self.signals.succeeded.emit(self.name, self.function())
        except Exception as exc:  # noqa: BLE001 - surfaced safely in the UI
            message = _record_exception(f"{self.name} task", exc)
            self.signals.failed.emit(self.name, message)
        finally:
            self.signals.finished.emit(self.name)


class UiSignals(QObject):
    backend_event = Signal(dict)
    # Use string tokens for worker lifetime tracking; never route pointer-sized
    # Python IDs through Qt's fixed-width integer signal conversions.
    worker_finished = Signal(str)


class CaptureMiniWindow(QWidget):
    """Tiny L.A.R.P.Y. mascot marker shown while the desktop snipping UI is active."""

    def __init__(self, icon: QIcon) -> None:
        flags = (
            Qt.WindowType.Tool
            | Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowDoesNotAcceptFocus
        )
        super().__init__(None, flags)
        self.setWindowTitle("L.A.R.P.Y. · Snapshot mode")
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating, True)
        self.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        self.setFixedSize(60, 60)
        self.setToolTip("L.A.R.P.Y. is in Snapshot mode · press Esc to cancel")

        frame = QFrame(self)
        frame.setObjectName("capture-mascot")
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.addWidget(frame)

        layout = QHBoxLayout(frame)
        layout.setContentsMargins(6, 6, 6, 6)
        mascot = QLabel(frame)
        mascot.setAlignment(Qt.AlignmentFlag.AlignCenter)
        pixmap = icon.pixmap(QSize(44, 44))
        if not pixmap.isNull():
            mascot.setPixmap(pixmap)
        else:
            mascot.setText("L")
        layout.addWidget(mascot)
        self.setStyleSheet(
            "QFrame#capture-mascot {"
            "background: rgba(15,13,22,238);"
            "border: 1px solid #66517f;"
            "border-radius: 19px;"
            "}"
            "QLabel { background: transparent; color: #e7dcff;"
            "font-size: 24px; font-weight: 900; }"
        )


class ApiKeyDialog(QDialog):
    def __init__(self) -> None:
        super().__init__()
        self.setWindowTitle("Connect L.A.R.P.Y.")
        self.setMinimumWidth(420)
        self.setWindowFlags(Qt.WindowType.Dialog | Qt.WindowType.FramelessWindowHint)
        self.setStyleSheet(APP_STYLE)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(24, 24, 24, 24)
        layout.setSpacing(13)
        eyebrow = QLabel("FIRST-TIME SETUP")
        eyebrow.setObjectName("eyebrow")
        title = QLabel("Connect your model.")
        title.setStyleSheet("font-size: 24px; font-weight: 800;")
        description = QLabel(
            "L.A.R.P.Y. uses your TokenRouter API key for cloud chat. "
            "The key is saved in your private user config and never shown again."
        )
        description.setObjectName("muted")
        description.setWordWrap(True)
        self.key_input = QLineEdit()
        self.key_input.setEchoMode(QLineEdit.EchoMode.Password)
        self.key_input.setPlaceholderText("Paste TokenRouter API key")
        connect_button = QPushButton("Save key and open L.A.R.P.Y.")
        connect_button.setObjectName("primary")
        connect_button.clicked.connect(self.accept)
        layout.addWidget(eyebrow)
        layout.addWidget(title)
        layout.addWidget(description)
        layout.addWidget(self.key_input)
        layout.addWidget(connect_button)
        self.key_input.returnPressed.connect(self.accept)

    def api_key(self) -> str:
        return self.key_input.text().strip()


class ComposerEdit(QPlainTextEdit):
    send_requested = Signal()

    def keyPressEvent(self, event: Any) -> None:  # noqa: N802 - Qt override
        enter_key = event.key() in (Qt.Key.Key_Return, Qt.Key.Key_Enter)
        plain_enter = enter_key and event.modifiers() in (
            Qt.KeyboardModifier.NoModifier,
            Qt.KeyboardModifier.KeypadModifier,
        )
        if plain_enter:
            event.accept()
            if not event.isAutoRepeat():
                self.send_requested.emit()
            return
        # Shift+Enter keeps Qt's native multiline behavior. Ctrl/Alt/Meta+Enter
        # and IME-related key events are also left to Qt instead of being sent.
        super().keyPressEvent(event)


class CompanionWindow(QMainWindow):
    def __init__(self, settings: Settings) -> None:
        super().__init__()
        self.settings = settings
        self.runtime = _build_runtime(settings)
        self.runtime.start()
        self.signals = UiSignals()
        self.runtime.set_emit(self.signals.backend_event.emit)
        self.signals.backend_event.connect(self._on_backend_event)
        self.signals.worker_finished.connect(self._task_finished)
        self.pool = QThreadPool.globalInstance()
        self._workers: dict[str, FunctionWorker] = {}
        self._worker_sequence = 0
        self._drag_offset: QPoint | None = None
        self._streaming = False
        self._turn_start_pending = False
        self._last_submitted_text = ""
        self._stream_text = ""
        self._stream_display_text = ""
        self._stream_pending_text = ""
        self._stream_browser: QTextBrowser | None = None
        self._stream_timer = QTimer(self)
        self._stream_timer.setInterval(28)
        self._stream_timer.timeout.connect(self._reveal_stream_word)
        self._pending_snapshot_text = ""
        self._current_extraction_id: int | None = None
        self._current_image_data: str | None = None
        self._state: dict[str, Any] = {}
        self._empty_state: QFrame | None = None
        self._snapshot_attachment_data_url: str | None = None
        self._snapshot_attachment_conversation_id: int | None = None
        self._snapshot_attachment_extraction_id: int | None = None
        self._snapshot_text_ready = False
        self._snapshot_read_button: QPushButton | None = None
        self._ocr_in_progress = False
        self._ocr_cancel_requested = False
        self._ocr_install_in_progress = False
        self._closing = False
        self._allow_close = False
        self._close_finalizing = False
        self._capture_geometry: Any | None = None
        self._capture_mini: CaptureMiniWindow | None = None

        self.setWindowTitle("L.A.R.P.Y.")
        self.setWindowFlags(Qt.WindowType.FramelessWindowHint | Qt.WindowType.Window)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.resize(420, 640)
        self.setMinimumSize(390, 560)
        self.setMaximumSize(980, 860)

        icon_path = _asset_path("icon.ico")
        if not icon_path.exists():
            icon_path = _asset_path("icon.png")
        if icon_path.exists():
            self.setWindowIcon(QIcon(str(icon_path)))

        shell = QFrame()
        shell.setObjectName("shell")
        root = QVBoxLayout(shell)
        root.setContentsMargins(13, 10, 13, 12)
        root.setSpacing(8)
        self.setCentralWidget(shell)
        root.addWidget(self._build_topbar())

        self.pages = QStackedWidget()
        self.chat_page = self._build_chat_page()
        self.reader_page = self._build_reader_page()
        self.settings_page = self._build_settings_page()
        for page in (self.chat_page, self.reader_page, self.settings_page):
            self.pages.addWidget(page)
        root.addWidget(self.pages, 1)
        footer = QHBoxLayout()
        footer.setContentsMargins(0, 0, 0, 0)
        footer.addStretch(1)
        self.size_grip = QSizeGrip(shell)
        self.size_grip.setFixedSize(16, 16)
        self.size_grip.setToolTip("Drag to resize L.A.R.P.Y.")
        footer.addWidget(
            self.size_grip,
            0,
            Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignBottom,
        )
        root.addLayout(footer)
        self.setStyleSheet(APP_STYLE)
        self._set_page("chat")
        self._run_task("bootstrap", self.runtime.bootstrap)

    def _build_topbar(self) -> QWidget:
        bar = QFrame()
        bar.setObjectName("topbar")
        layout = QHBoxLayout(bar)
        layout.setContentsMargins(3, 0, 3, 7)
        layout.setSpacing(8)
        brand = QLabel("L.A.R.P.Y.")
        brand.setObjectName("brand")
        brand.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        self.status_label = QLabel("STARTING")
        self.status_label.setObjectName("status")
        self.status_label.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        layout.addWidget(brand)
        layout.addSpacing(8)
        layout.addWidget(self.status_label)
        layout.addStretch(1)
        new_chat = QPushButton("＋")
        new_chat.setObjectName("window-control")
        new_chat.setToolTip("Start a new conversation")
        new_chat.clicked.connect(self._new_conversation)
        layout.addWidget(new_chat)
        settings = QPushButton("⚙")
        settings.setObjectName("window-control")
        settings.setToolTip("Settings")
        settings.clicked.connect(lambda: self._set_page("settings"))
        minimize = QPushButton("—")
        minimize.setObjectName("window-control")
        minimize.clicked.connect(self.showMinimized)
        expand = QPushButton("□")
        expand.setObjectName("window-control")
        expand.setToolTip("Expand workspace")
        expand.clicked.connect(self._toggle_expand)
        close = QPushButton("×")
        close.setObjectName("close-control")
        close.clicked.connect(self.close)
        layout.addWidget(settings)
        layout.addWidget(minimize)
        layout.addWidget(expand)
        layout.addWidget(close)
        bar.mousePressEvent = self._topbar_mouse_press  # type: ignore[method-assign]
        bar.mouseMoveEvent = self._topbar_mouse_move  # type: ignore[method-assign]
        bar.mouseReleaseEvent = self._topbar_mouse_release  # type: ignore[method-assign]
        return bar

    def _build_chat_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(3, 5, 3, 2)
        layout.setSpacing(8)
        heading = QHBoxLayout()
        title = QLabel("Chat")
        title.setStyleSheet("font-size:16px;font-weight:800;")
        self.history_button = QPushButton("History")
        self.history_button.setObjectName("quiet")
        self.history_button.setToolTip("Open a previous conversation")
        self.history_button.clicked.connect(self._show_history)
        heading.addWidget(title)
        heading.addStretch(1)
        heading.addWidget(self.history_button)
        layout.addLayout(heading)

        self.chat_scroll = QScrollArea()
        self.chat_scroll.setWidgetResizable(True)
        self.chat_scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.chat_messages = QWidget()
        self.chat_messages.setObjectName("chatMessages")
        self.chat_messages.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        self.chat_messages.setStyleSheet("background-color: #0b0b0f;")
        self.chat_messages_layout = QVBoxLayout(self.chat_messages)
        self.chat_messages_layout.setContentsMargins(2, 4, 2, 4)
        self.chat_messages_layout.setSpacing(9)
        self.chat_messages_layout.addStretch(1)
        self.chat_scroll.setWidget(self.chat_messages)
        self.chat_scroll.setFrameShape(QFrame.Shape.NoFrame)
        self.chat_scroll.viewport().setStyleSheet("background-color: #0b0b0f;")
        self.chat_scroll.viewport().setAutoFillBackground(True)
        layout.addWidget(self.chat_scroll, 1)

        composer_card = QFrame()
        composer_card.setObjectName("card")
        composer_layout = QVBoxLayout(composer_card)
        composer_layout.setContentsMargins(9, 8, 9, 8)
        composer_layout.setSpacing(6)
        self.composer = ComposerEdit()
        self.composer.setPlaceholderText("Message L.A.R.P.Y.  ·  Ask, solve, understand…")
        self.composer.setMinimumHeight(44)
        self.composer.setMaximumHeight(132)
        self.composer.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAsNeeded)
        self.composer.textChanged.connect(self._resize_composer)
        self.composer.send_requested.connect(self._send_chat)
        composer_layout.addWidget(self.composer)

        controls = QHBoxLayout()
        self.snapshot_button = QPushButton("▣  Snapshot")
        self.snapshot_button.setObjectName("quiet")
        self.snapshot_button.setToolTip("Take a screenshot of a region of your screen")
        self.snapshot_button.clicked.connect(self._capture_screen)

        tools_menu = QMenu(self)
        study_actions = (
            (
                "Explain step by step",
                "Explain this topic or problem step by step, starting with the intuition: ",
            ),
            (
                "Build a study plan",
                "Build a realistic study plan for this goal or exam: ",
            ),
            (
                "Summarize into notes",
                "Turn this material into concise, structured study notes: ",
            ),
            (
                "Quiz me",
                "Quiz me on this topic one question at a time. Wait for "
                "my answer before giving the next question: ",
            ),
            (
                "Make flashcards",
                "Create concise question-and-answer flashcards from this material: ",
            ),
            (
                "Break a task into steps",
                "Break this goal into concrete steps. Help me work through them one at a time: ",
            ),
        )
        for label, prompt in study_actions:
            action = tools_menu.addAction(label)
            action.triggered.connect(
                lambda _checked=False, selected=prompt: self._insert_study_prompt(selected)
            )
        tools_button = QPushButton("Tools ▾")
        tools_button.setObjectName("quiet")
        tools_button.setMenu(tools_menu)
        tools_button.setToolTip("Optional study prompt shortcuts")

        self.chat_send_button = QPushButton("Send  ↗")
        self.chat_send_button.setObjectName("primary")
        self.chat_send_button.clicked.connect(self._send_chat)
        self.chat_stop_button = QPushButton("Stop")
        self.chat_stop_button.setVisible(False)
        self.chat_stop_button.clicked.connect(self._cancel_chat)
        self.ocr_cancel_button = QPushButton("Cancel read")
        self.ocr_cancel_button.setObjectName("quiet")
        self.ocr_cancel_button.setVisible(False)
        self.ocr_cancel_button.clicked.connect(self._cancel_ocr)
        controls.addWidget(self.snapshot_button)
        controls.addWidget(tools_button)
        controls.addStretch(1)
        controls.addWidget(self.ocr_cancel_button)
        controls.addWidget(self.chat_stop_button)
        controls.addWidget(self.chat_send_button)
        composer_layout.addLayout(controls)
        layout.addWidget(composer_card)
        return page

    def _build_reader_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(3, 6, 3, 2)
        layout.setSpacing(9)
        heading = QHBoxLayout()
        back = QPushButton("‹  Chat")
        back.setObjectName("quiet")
        back.clicked.connect(lambda: self._set_page("chat"))
        title = QLabel("Snapshot")
        title.setStyleSheet("font-size:17px;font-weight:800;")
        self.reader_status = QLabel("LOCAL · PRIVATE")
        self.reader_status.setObjectName("status")
        heading.addWidget(back)
        heading.addWidget(title)
        heading.addStretch(1)
        heading.addWidget(self.reader_status)
        layout.addLayout(heading)

        image_actions = QHBoxLayout()
        open_button = QPushButton("＋  Import")
        open_button.clicked.connect(self._import_image)
        self.capture_button = QPushButton("▣  Capture screen")
        self.capture_button.setToolTip("Open the screen region selector")
        self.capture_button.clicked.connect(self._capture_screen)
        image_actions.addWidget(open_button)
        image_actions.addWidget(self.capture_button)
        layout.addLayout(image_actions)

        self.image_preview = QLabel("Drop in a page, formula or screenshot")
        self.image_preview.setObjectName("preview")
        self.image_preview.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.image_preview.setMinimumHeight(108)
        self.image_preview.setMaximumHeight(132)
        self.image_preview.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        layout.addWidget(self.image_preview)

        editor_header = QHBoxLayout()
        editor_title = QLabel("EXTRACTED TEXT  /  MATH")
        editor_title.setObjectName("section-title")
        self.ocr_button = QPushButton("Run local OCR")
        self.ocr_button.clicked.connect(self._ocr_action)
        editor_header.addWidget(editor_title)
        editor_header.addStretch(1)
        editor_header.addWidget(self.ocr_button)
        layout.addLayout(editor_header)

        self.reader_editor = QPlainTextEdit()
        self.reader_editor.setPlaceholderText(
            "OCR text and LaTeX will appear here. Correct symbols before sending."
        )
        self.reader_editor.setMinimumHeight(124)
        layout.addWidget(self.reader_editor, 1)
        self.reader_question = QLineEdit()
        self.reader_question.setPlaceholderText("Optional question for Ask mode…")
        layout.addWidget(self.reader_question)

        mode_grid = QGridLayout()
        mode_grid.setSpacing(6)
        for index, (label, mode) in enumerate(
            (
                ("Explain", "explain"),
                ("Math tutor", "math_tutor"),
                ("Solve", "solve"),
                ("Study notes", "notes"),
                ("Quiz", "quiz"),
                ("Ask", "ask"),
            )
        ):
            button = QPushButton(label)
            button.setObjectName("primary" if mode in ("explain", "math_tutor") else "tile")
            button.clicked.connect(
                lambda _checked=False, selected=mode: self._send_reader(selected)
            )
            mode_grid.addWidget(button, index // 3, index % 3)
        layout.addLayout(mode_grid)

        footer = QHBoxLayout()
        self.reader_feedback = QLabel("Images stay local. Only reviewed extracted text is sent.")
        self.reader_feedback.setObjectName("small")
        save_button = QPushButton("Save page")
        save_button.clicked.connect(self._save_reader)
        footer.addWidget(self.reader_feedback, 1)
        footer.addWidget(save_button)
        layout.addLayout(footer)
        return page

    def _build_settings_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(5, 8, 5, 3)
        layout.setSpacing(13)
        header = QHBoxLayout()
        back = QPushButton("‹  Chat")
        back.setObjectName("quiet")
        back.clicked.connect(lambda: self._set_page("chat"))
        title = QLabel("Settings")
        title.setStyleSheet("font-size:18px;font-weight:800;")
        header.addWidget(back)
        header.addWidget(title)
        header.addStretch(1)
        layout.addLayout(header)

        provider_card = QFrame()
        provider_card.setObjectName("card")
        provider_layout = QVBoxLayout(provider_card)
        provider_layout.setContentsMargins(15, 14, 15, 14)
        eyebrow = QLabel("MODEL CONNECTION")
        eyebrow.setObjectName("eyebrow")
        provider_name = QLabel("TokenRouter  /  OpenAI-compatible")
        provider_name.setStyleSheet("font-size:14px;font-weight:800;")
        self.settings_model = QLabel(self.settings.model)
        self.settings_model.setObjectName("muted")
        self.settings_url = QLabel(self.settings.base_url)
        self.settings_url.setObjectName("small")
        self.settings_key_state = QLabel("API key configured")
        self.settings_key_state.setObjectName("small")
        buttons = QHBoxLayout()
        change_key = QPushButton("Change API key")
        change_key.clicked.connect(self._change_api_key)
        self.test_connection_button = QPushButton("Test connection")
        self.test_connection_button.setObjectName("primary")
        self.test_connection_button.clicked.connect(self._test_connection)
        buttons.addWidget(change_key)
        buttons.addWidget(self.test_connection_button)
        self.connection_feedback = QLabel("Connection has not been tested in this session.")
        self.connection_feedback.setObjectName("small")
        provider_layout.addWidget(eyebrow)
        provider_layout.addWidget(provider_name)
        provider_layout.addWidget(self.settings_model)
        provider_layout.addWidget(self.settings_url)
        provider_layout.addWidget(self.settings_key_state)
        provider_layout.addLayout(buttons)
        provider_layout.addWidget(self.connection_feedback)
        layout.addWidget(provider_card)

        privacy_card = QFrame()
        privacy_card.setObjectName("card")
        privacy_layout = QVBoxLayout(privacy_card)
        privacy_layout.setContentsMargins(15, 14, 15, 14)
        privacy_title = QLabel("LOCAL BY DEFAULT")
        privacy_title.setObjectName("eyebrow")
        privacy_copy = QLabel(
            "Chats and Reader pages are stored on this device. Captured images are not "
            "uploaded by the default text-only model route. Only the text you explicitly "
            "send leaves your device."
        )
        privacy_copy.setWordWrap(True)
        privacy_copy.setObjectName("muted")
        privacy_layout.addWidget(privacy_title)
        privacy_layout.addWidget(privacy_copy)
        layout.addWidget(privacy_card)

        limits = QLabel(
            "Voice is disabled. Local OCR uses the optional Pix2Text CPU extra. "
            "From WSLg, Snapshot opens Windows Snipping Tool and returns the crop to Chat."
        )
        limits.setObjectName("small")
        limits.setWordWrap(True)
        layout.addWidget(limits)
        layout.addStretch(1)
        return page

    def _set_page(self, name: str) -> None:
        mapping = {"chat": 0, "reader": 1, "settings": 2}
        self.pages.setCurrentIndex(mapping[name])
        if name == "chat":
            self.composer.setFocus()
        elif name == "reader":
            self.reader_editor.setFocus()

    def _run_task(self, name: str, function: Callable[[], Any]) -> None:
        worker = FunctionWorker(name, function)
        worker.signals.succeeded.connect(self._task_succeeded)
        worker.signals.failed.connect(self._task_failed)
        self._worker_sequence += 1
        worker_key = str(self._worker_sequence)
        worker.signals.finished.connect(
            lambda _name, key=worker_key: self.signals.worker_finished.emit(key)
        )
        self._workers[worker_key] = worker
        self.pool.start(worker)

    def _task_finished(self, worker_key: str) -> None:
        self._workers.pop(worker_key, None)
        if self._closing and not self._workers:
            QTimer.singleShot(50, self._finish_close_if_ready)

    def _task_succeeded(self, name: str, result: Any) -> None:
        if self._closing:
            return
        if name == "bootstrap":
            self._ocr_install_in_progress = False
            self._apply_state(result)
            startup_error = result.get("startup_error")
            ocr_state = result.get("reader", {}).get("ocr", {})
            ocr_available = bool(ocr_state.get("available"))
            self._configure_ocr_action_buttons()
            if not ocr_available:
                self.reader_feedback.setText(
                    str(ocr_state.get("reason") or "Local OCR is not installed.")
                    + " Choose Install OCR (CPU) to set it up in this environment."
                )
            else:
                self.reader_feedback.setText(
                    "Local Pix2Text is ready · review extracted text before sending."
                )
            if startup_error:
                self._set_status("CHECK STORAGE")
                self.connection_feedback.setText(startup_error)
            else:
                self._set_status("READY")
        elif name == "install_ocr":
            # Keep install actions disabled until bootstrap verifies Pix2Text in
            # this interpreter; otherwise users can accidentally start two installs.
            self._ocr_install_in_progress = True
            self.reader_feedback.setText("CPU OCR installed · verifying this environment…")
            self._set_status("CHECKING OCR")
            self._configure_ocr_action_buttons()
            self._run_task("bootstrap", self.runtime.bootstrap)
        elif name == "windows_region_capture":
            if not result:
                self._restore_after_capture()
                self._set_status("SNAPSHOT CANCELLED")
                self._set_reader_status("Snapshot cancelled. Nothing was saved.")
                return
            image_path = str(result)
            # Restore the window now, but keep Snapshot disabled until the
            # background import finishes so two captures cannot race each other.
            self._restore_after_capture(reenable_actions=False)
            self._set_status("IMPORTING SNAPSHOT")
            self._set_reader_status("Screenshot captured · adding it to Chat…")
            self._run_task(
                "windows_snip_import",
                lambda: self.runtime.import_image_path(image_path),
            )
        elif name in ("import", "capture", "windows_snip_import", "ocr", "save_reader"):
            if name == "windows_snip_import":
                self.snapshot_button.setEnabled(True)
                self.capture_button.setEnabled(True)
            if name == "capture" or (
                name == "windows_snip_import" and self._capture_geometry is not None
            ):
                self._restore_after_capture()
            if result.get("cancelled"):
                self._set_reader_status("Capture cancelled")
                return
            extraction = result.get("extraction") or result
            self._set_reader_content(extraction)
            if name in ("windows_snip_import", "capture") and self._current_image_data:
                active = self._state.get("active_conversation") or {}
                active_id = active.get("id")
                self._snapshot_attachment_conversation_id = (
                    active_id if isinstance(active_id, int) else None
                )
                self._snapshot_text_ready = False
                self._snapshot_attachment_data_url = self._current_image_data
                self._snapshot_attachment_extraction_id = self._current_extraction_id
                self.chat_page_add_snapshot_attachment(
                    self._current_image_data,
                    self._current_extraction_id,
                )
            if name in ("windows_snip_import", "capture"):
                self._set_page("chat")
                ocr_available = bool(self._state.get("reader", {}).get("ocr", {}).get("available"))
                if ocr_available:
                    self._set_reader_status(
                        "Screenshot attached. Press Read text when you want local OCR."
                    )
                    self._set_status("SNAPSHOT READY")
                else:
                    self._set_reader_status(
                        "Screenshot is attached locally. Install CPU OCR to read its contents."
                    )
                    screenshot_notice = "Screenshot attached. Local OCR is not installed yet; " + (
                        "the image itself is not uploaded to the text model."
                    )
                    self.chat_page_add_bubble("assistant", screenshot_notice)
                    self._set_status("SNAPSHOT READY")
            if name == "import":
                self._set_reader_status("Image loaded · run local OCR")
            elif name in ("capture", "windows_snip_import"):
                self._set_reader_status("Snapshot ready · run local OCR or edit the extracted text")
            elif name == "ocr":
                self._ocr_in_progress = False
                self._ocr_cancel_requested = False
                self.ocr_cancel_button.setVisible(False)
                self._snapshot_text_ready = True
                self._configure_ocr_action_buttons()
                self._set_reader_content(extraction)
                extracted_text = str(extraction.get("markdown", "")).strip()
                if extracted_text:
                    self._pending_snapshot_text = extracted_text
                    self.chat_page_add_bubble(
                        "assistant",
                        "Screenshot captured. I’ve read the text locally — ask me about it.",
                    )
                    self._set_reader_status(
                        "Screenshot text is ready and will be included with your next message."
                    )
                    self._set_status("SNAPSHOT READY")
                else:
                    self._set_reader_status(
                        "OCR complete · no text found. You can edit it in Snapshot."
                    )
            else:
                self._set_reader_status("Page saved locally")
        elif name == "send_reader":
            self._set_page("chat")
            self._set_status("WORKING")
        elif name == "test_connection":
            self.test_connection_button.setEnabled(True)
            success = result.get("status") == "ok" or bool(
                result.get("success", result.get("ok", False))
            )
            if success:
                message = (
                    f"Connected to {result.get('model', self.settings.model)} "
                    f"in {result.get('latency_ms', '?')} ms."
                )
            else:
                message = result.get("message") or result.get("detail")
                if not message:
                    message = "Provider connection failed."
            self.connection_feedback.setText(str(message))
            self.connection_feedback.setStyleSheet(
                f"color:{PALETTE['accent'] if success else PALETTE['danger']};"
            )
            self._set_status("CONNECTED" if success else "API ERROR")
        elif name == "load_conversation":
            active = result.get("active_conversation") or {}
            target_id = active.get("id")
            if target_id != self._snapshot_attachment_conversation_id:
                self._snapshot_attachment_data_url = None
                self._snapshot_attachment_conversation_id = None
                self._snapshot_attachment_extraction_id = None
                self._snapshot_text_ready = False
                self._snapshot_read_button = None
                self._pending_snapshot_text = ""
            self._apply_state(result)
            self._set_page("chat")
        elif name == "new_conversation":
            self._snapshot_attachment_data_url = None
            self._snapshot_attachment_conversation_id = None
            self._snapshot_attachment_extraction_id = None
            self._snapshot_text_ready = False
            self._snapshot_read_button = None
            self._pending_snapshot_text = ""
            self._apply_state(result)
            self.chat_page_clear()
            self._set_page("chat")
        elif name == "start_turn":
            self._set_page("chat")
        elif name == "cancel_turn":
            self._set_status("STOPPED")

    def _task_failed(self, name: str, message: str) -> None:
        if self._closing:
            return
        self._set_status("NEEDS ATTENTION")
        if name == "test_connection":
            self.test_connection_button.setEnabled(True)
            self.connection_feedback.setText(message)
            self.connection_feedback.setStyleSheet(f"color:{PALETTE['danger']};")
        elif name == "install_ocr":
            self._ocr_install_in_progress = False
            self._configure_ocr_action_buttons()
            self._set_status("OCR INSTALL FAILED")
            self.reader_feedback.setText(message)
            self.chat_page_add_bubble("assistant", f"CPU OCR could not be installed: {message}")
        elif name == "ocr":
            self._ocr_in_progress = False
            was_cancelled = self._ocr_cancel_requested
            self._ocr_cancel_requested = False
            self.ocr_cancel_button.setVisible(False)
            self._configure_ocr_action_buttons()
            if was_cancelled:
                self._set_status("READING STOPPED")
                self._set_reader_status("Local reading cancelled.")
            else:
                lowered = message.lower()
                if (
                    "runtime dependency is missing" in lowered
                    or "its imports failed" in lowered
                    or "package is not installed" in lowered
                ):
                    reader_state = self._state.setdefault("reader", {})
                    reader_state["ocr"] = {"available": False, "reason": message}
                    self._configure_ocr_action_buttons()
                self._set_reader_status(message)
                self.chat_page_add_bubble(
                    "assistant", f"Screenshot captured, but local reading failed: {message}"
                )
        elif name == "windows_snip_import":
            self.snapshot_button.setEnabled(True)
            self.capture_button.setEnabled(True)
            if not self.isVisible():
                self._restore_after_capture()
            self._set_status("SNAPSHOT FAILED")
            self.chat_page_add_bubble("assistant", f"Screenshot import failed: {message}")
        elif name in ("import", "capture"):
            if name == "capture":
                self._restore_after_capture()
            self._set_reader_status(message)
        elif name == "windows_region_capture":
            self._restore_after_capture()
            self._set_status("SNAPSHOT FAILED")
            self.chat_page_add_bubble("assistant", f"Snapshot failed: {message}")
        elif name == "start_turn":
            self._turn_start_pending = False
            self.chat_send_button.setVisible(True)
            self.chat_stop_button.setVisible(False)
            self.chat_page_add_bubble("assistant", f"**Could not send message**\n\n{message}")
            if not self.composer.toPlainText().strip() and self._last_submitted_text:
                self.composer.setPlainText(self._last_submitted_text)
            self.composer.setFocus()
            self._scroll_chat_to_bottom()
        elif name == "bootstrap":
            self._ocr_install_in_progress = False
            self._configure_ocr_action_buttons()
            QMessageBox.critical(self, "L.A.R.P.Y. could not start", message)
        else:
            self.reader_feedback.setText(message)

    def _apply_state(self, payload: dict[str, Any]) -> None:
        self._state = {**self._state, **payload}
        messages = payload.get("messages", [])
        self.chat_page_render(messages)

    def _on_backend_event(self, event: dict[str, Any]) -> None:
        event_type = event.get("type")
        if event_type == "turn_started":
            self._turn_start_pending = False
            self._streaming = True
            self._stream_text = ""
            self._stream_display_text = ""
            self._stream_pending_text = ""
            self._stream_browser = self.chat_page_add_bubble("assistant", "Thinking…")
            self.chat_send_button.setVisible(False)
            self.chat_stop_button.setVisible(True)
            self._set_status("THINKING")
            self._set_page("chat")
        elif event_type == "text_delta":
            self._stream_text += str(event.get("text", ""))
            self._stream_pending_text += str(event.get("text", ""))
            if self._stream_browser is not None:
                self._stream_browser.setPlainText(self._stream_display_text or "Thinking…")
            if not self._stream_timer.isActive():
                self._stream_timer.start()
            self._set_status("WRITING")
        elif event_type == "turn_complete":
            self._stream_timer.stop()
            self._stream_display_text = self._stream_text
            if self._stream_browser is not None:
                self._stream_browser.setMarkdown(self._stream_text)
            self._streaming = False
            self._turn_start_pending = False
            self._last_submitted_text = ""
            self._stream_pending_text = ""
            self.chat_send_button.setVisible(True)
            self.chat_stop_button.setVisible(False)
            self._stream_browser = None
            self._apply_state(event)
            self.composer.setFocus()
            self._set_status("READY")
        elif event_type == "turn_error":
            self._stream_timer.stop()
            self._streaming = False
            self._turn_start_pending = False
            self._stream_pending_text = ""
            self.chat_send_button.setVisible(True)
            self.chat_stop_button.setVisible(False)
            message = str(event.get("message", "The request failed."))
            if self._stream_browser is not None and self._stream_text:
                # Finish rendering the received text, then make the failure visible.
                # A partial reply is not a successful/completed assistant response.
                self._stream_browser.setMarkdown(self._stream_text)
                self.chat_page_add_bubble(
                    "assistant",
                    f"**Request interrupted**\n\n{message}\n\nThe partial reply was not saved.",
                )
            elif self._stream_browser is not None:
                self._stream_browser.setMarkdown(f"**Request failed**\n\n{message}")
            else:
                self.chat_page_add_bubble("assistant", f"**Request failed**\n\n{message}")
            self._stream_browser = None
            if not self.composer.toPlainText().strip() and self._last_submitted_text:
                self.composer.setPlainText(self._last_submitted_text)
                cursor = self.composer.textCursor()
                cursor.movePosition(QTextCursor.MoveOperation.End)
                self.composer.setTextCursor(cursor)
            self.composer.setFocus()
            self._scroll_chat_to_bottom()
            self._set_status("API ERROR")
        elif event_type == "turn_cancelled":
            self._stream_timer.stop()
            self._streaming = False
            self._turn_start_pending = False
            self._stream_pending_text = ""
            self.chat_send_button.setVisible(True)
            self.chat_stop_button.setVisible(False)
            if self._stream_browser is not None and self._stream_text:
                self._stream_browser.setMarkdown(self._stream_text)
                self.chat_page_add_bubble(
                    "assistant",
                    "Generation stopped. The partial reply was not saved.",
                )
            elif self._stream_browser is not None:
                self._stream_browser.setPlainText("Generation stopped.")
            self._stream_browser = None
            if not self.composer.toPlainText().strip() and self._last_submitted_text:
                self.composer.setPlainText(self._last_submitted_text)
                cursor = self.composer.textCursor()
                cursor.movePosition(QTextCursor.MoveOperation.End)
                self.composer.setTextCursor(cursor)
            self.composer.setFocus()
            self._scroll_chat_to_bottom()
            self._set_status("STOPPED")
        elif event_type == "reader_ocr_started":
            self._set_reader_status("Reading page locally…")
        elif event_type == "reader_ocr_error":
            self._set_reader_status(str(event.get("message", "OCR failed.")))

    def _build_empty_state(self) -> QFrame:
        frame = QFrame()
        frame.setObjectName("empty-state")
        layout = QVBoxLayout(frame)
        layout.setContentsMargins(10, 12, 10, 12)
        layout.setSpacing(9)

        heading = QLabel("What are we working on?")
        heading.setAlignment(Qt.AlignmentFlag.AlignCenter)
        heading.setStyleSheet("font-size:20px;font-weight:750;color:#eeeaf5;")
        description = QLabel(
            "Ask a question, work through a problem, or bring a page into the chat."
        )
        description.setAlignment(Qt.AlignmentFlag.AlignCenter)
        description.setWordWrap(True)
        description.setStyleSheet("font-size:11px;color:#91899f;")
        layout.addWidget(heading)
        layout.addWidget(description)

        actions = QHBoxLayout()
        actions.setSpacing(6)
        for label, prompt in (
            ("Explain a concept", "Explain this concept clearly, with an example: "),
            ("Solve a problem", "Help me solve this problem step by step: "),
            ("Plan my study", "Help me make a focused study plan for: "),
        ):
            button = QPushButton(label)
            button.setObjectName("quick-prompt")
            button.clicked.connect(
                lambda _checked=False, value=prompt: self._insert_study_prompt(value)
            )
            actions.addWidget(button)
        layout.addSpacing(5)
        layout.addLayout(actions)
        return frame

    def chat_page_add_bubble(self, role: str, content: str) -> QTextBrowser:
        if self._empty_state is not None:
            while self.chat_messages_layout.count():
                item = self.chat_messages_layout.takeAt(0)
                if item is None:
                    continue
                widget = item.widget()
                if widget is not None:
                    widget.deleteLater()
            self._empty_state = None
            self.chat_messages_layout.addStretch(1)

        frame = QFrame()
        frame.setObjectName("message-user" if role == "user" else "message-assistant")
        row = QHBoxLayout(frame)
        row.setContentsMargins(9, 8, 9, 8)
        browser = QTextBrowser()
        browser.setOpenExternalLinks(False)
        browser.setFrameShape(QFrame.Shape.NoFrame)
        browser.setStyleSheet(
            "QTextBrowser { background: transparent; color: #e9e5f1; border: 0; }"
        )
        browser.viewport().setStyleSheet("background: transparent;")
        browser.setMinimumWidth(0)
        browser.setMaximumWidth(292)
        browser.setMaximumHeight(420)
        browser.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        browser.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        browser.setSizePolicy(QSizePolicy.Policy.Preferred, QSizePolicy.Policy.Fixed)
        if role == "user":
            browser.setPlainText(content)
            row.addStretch(1)
            row.addWidget(browser, 0, Qt.AlignmentFlag.AlignRight)
        else:
            browser.setMarkdown(content)
            row.addWidget(browser, 0, Qt.AlignmentFlag.AlignLeft)
            row.addStretch(1)
        browser.document().setDocumentMargin(1)
        browser.document().adjustSize()
        browser.setFixedHeight(min(420, max(30, int(browser.document().size().height()) + 14)))
        self.chat_messages_layout.insertWidget(max(0, self.chat_messages_layout.count() - 1), frame)
        return browser

    def chat_page_add_snapshot_attachment(self, data_url: str, extraction_id: int | None) -> None:
        """Show the local crop and an explicit, optional OCR action in Chat."""
        if self._empty_state is not None:
            while self.chat_messages_layout.count():
                item = self.chat_messages_layout.takeAt(0)
                if item is None:
                    continue
                widget = item.widget()
                if widget is not None:
                    widget.deleteLater()
            self._empty_state = None
            self.chat_messages_layout.addStretch(1)

        try:
            encoded = data_url.split(",", 1)[1]
            image_bytes = base64.b64decode(encoded, validate=True)
            pixmap = QPixmap()
            if not pixmap.loadFromData(image_bytes):
                raise ValueError("Invalid screenshot image.")
        except (IndexError, ValueError, TypeError):
            self.chat_page_add_bubble(
                "assistant", "Screenshot captured locally, but its preview could not be displayed."
            )
            return

        frame = QFrame()
        frame.setObjectName("message-user")
        frame.setMaximumWidth(300)
        attachment_layout = QVBoxLayout(frame)
        attachment_layout.setContentsMargins(8, 8, 8, 8)
        attachment_layout.setSpacing(6)
        caption = QLabel("SCREENSHOT ATTACHED")
        caption.setObjectName("small")
        preview = QLabel()
        preview.setAlignment(Qt.AlignmentFlag.AlignCenter)
        preview.setPixmap(
            pixmap.scaled(
                268,
                176,
                Qt.AspectRatioMode.KeepAspectRatio,
                Qt.TransformationMode.SmoothTransformation,
            )
        )
        preview.setToolTip("Stored locally. The screenshot itself is not uploaded to chat.")
        attachment_layout.addWidget(caption)
        attachment_layout.addWidget(preview)

        read_button = QPushButton()
        read_button.setObjectName("quick-prompt")
        self._snapshot_read_button = read_button
        self._snapshot_attachment_extraction_id = extraction_id
        self._configure_snapshot_read_button()
        attachment_layout.addWidget(read_button)

        row = QHBoxLayout()
        row.addStretch(1)
        row.addWidget(frame, 0, Qt.AlignmentFlag.AlignRight)
        wrapper = QWidget()
        wrapper.setLayout(row)
        self.chat_messages_layout.insertWidget(
            max(0, self.chat_messages_layout.count() - 1), wrapper
        )
        self._scroll_chat_to_bottom()

    def chat_page_render(self, messages: list[dict[str, Any]]) -> None:
        while self.chat_messages_layout.count():
            item = self.chat_messages_layout.takeAt(0)
            if item is None:
                continue
            widget = item.widget()
            if widget is not None:
                widget.deleteLater()
        self._empty_state = None

        visible_messages = [
            message
            for message in messages
            if str(message.get("role", "")) in ("user", "assistant")
            and str(message.get("content", ""))
        ]
        if not visible_messages:
            self.chat_messages_layout.addStretch(1)
            self._empty_state = self._build_empty_state()
            self.chat_messages_layout.addWidget(self._empty_state, 0, Qt.AlignmentFlag.AlignCenter)
            self.chat_messages_layout.addStretch(1)
            active = self._state.get("active_conversation") or {}
            active_id = active.get("id")
            if (
                self._snapshot_attachment_data_url
                and active_id == self._snapshot_attachment_conversation_id
            ):
                self.chat_page_add_snapshot_attachment(
                    self._snapshot_attachment_data_url,
                    self._snapshot_attachment_extraction_id,
                )
            else:
                self._scroll_chat_to_bottom()
            return

        # Keep a trailing stretch in place before inserting so messages append
        # in chronological order and live stream bubbles can be inserted above it.
        self.chat_messages_layout.addStretch(1)
        for message in visible_messages:
            self.chat_page_add_bubble(
                str(message.get("role", "assistant")),
                str(message.get("content", "")),
            )
        active = self._state.get("active_conversation") or {}
        active_id = active.get("id")
        if (
            self._snapshot_attachment_data_url
            and active_id == self._snapshot_attachment_conversation_id
        ):
            self.chat_page_add_snapshot_attachment(
                self._snapshot_attachment_data_url,
                self._snapshot_attachment_extraction_id,
            )
        self._scroll_chat_to_bottom()

    def chat_page_clear(self) -> None:
        self.chat_page_render([])

    def _scroll_chat_to_bottom(self) -> None:
        def scroll() -> None:
            bar = self.chat_scroll.verticalScrollBar()
            bar.setValue(bar.maximum())

        QTimer.singleShot(20, scroll)

    def _resize_composer(self) -> None:
        document = self.composer.document()
        line_height = self.composer.fontMetrics().lineSpacing()
        lines = max(1, document.blockCount())
        measured = int(document.size().height() * line_height / max(1, line_height))
        target = max(44, min(132, measured + 22, lines * line_height + 22))
        self.composer.setFixedHeight(target)

    def _reveal_stream_word(self) -> None:
        pending = self._stream_pending_text
        if not pending or self._stream_browser is None:
            if not pending:
                self._stream_timer.stop()
            return
        # Reveal one complete word (including its following whitespace) per tick.
        split_at = -1
        for index, character in enumerate(pending):
            if character.isspace():
                split_at = index + 1
                break
        if split_at < 0:
            # Keep an unfinished word buffered until the next provider chunk.
            return
        self._stream_display_text += pending[:split_at]
        self._stream_pending_text = pending[split_at:]
        self._stream_browser.setPlainText(self._stream_display_text)
        self._scroll_chat_to_bottom()

    def _send_chat(self) -> None:
        text = self.composer.toPlainText().strip()
        if not text or self._streaming or self._turn_start_pending:
            return
        if self._pending_snapshot_text:
            text = (
                f"{text}\n\n[Text extracted from the attached screenshot]\n"
                f"{self._pending_snapshot_text}"
            )
            self._pending_snapshot_text = ""
            self._set_reader_status("Screenshot text attached to your message.")
        self._turn_start_pending = True
        self._last_submitted_text = text
        self.composer.clear()
        self.chat_page_add_bubble("user", text)
        self._run_task("start_turn", lambda: self.runtime.start_turn(text))
        self._set_status("SENDING")
        # A mouse click gives the Send button focus; put keyboard focus back
        # into the editor immediately so the next typed message is not lost.
        self.composer.setFocus()

    def _cancel_chat(self) -> None:
        if self._streaming:
            self._run_task("cancel_turn", self.runtime.cancel_turn)

    def _new_conversation(self) -> None:
        if self._streaming or self._turn_start_pending:
            self._set_status("WAIT FOR THE CURRENT REPLY")
            return
        self._run_task("new_conversation", self.runtime.new_conversation)

    def _load_conversation(self, conversation_id: int) -> None:
        if self._streaming or self._turn_start_pending:
            self._set_status("WAIT FOR THE CURRENT REPLY")
            return
        self._run_task(
            "load_conversation",
            lambda: self.runtime.load_conversation(conversation_id),
        )

    def _show_history(self) -> None:
        menu = QMenu(self)
        conversations = self._state.get("conversations", [])
        if not conversations:
            empty = menu.addAction("No saved conversations yet")
            empty.setEnabled(False)
        else:
            for item in conversations[:20]:
                title = str(item.get("title") or "Untitled conversation")
                identifier = item.get("id")
                action = menu.addAction(title)
                if isinstance(identifier, int):
                    action.triggered.connect(
                        lambda _checked=False, selected=identifier: self._load_conversation(
                            selected
                        )
                    )
                else:
                    action.setEnabled(False)
        menu.exec(self.history_button.mapToGlobal(QPoint(0, self.history_button.height())))

    def _insert_study_prompt(self, prompt: str) -> None:
        current = self.composer.toPlainText().strip()
        self.composer.setPlainText(f"{current}\n\n{prompt}" if current else prompt)
        self.composer.setFocus()
        cursor = self.composer.textCursor()
        cursor.movePosition(QTextCursor.MoveOperation.End)
        self.composer.setTextCursor(cursor)

    def _import_image(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self,
            "Import a page or screenshot",
            str(Path.home()),
            "Images (*.png *.jpg *.jpeg *.webp *.bmp *.tif *.tiff)",
        )
        if path:
            self._set_page("reader")
            self._set_reader_status("Loading image…")
            self._run_task("import", lambda: self.runtime.import_image_path(path))

    def _capture_screen(self) -> None:
        """Switch to the tiny L.A.R.P.Y. mascot while the desktop selector is active."""
        self._set_reader_status("Select a region. Press Esc to cancel.")
        self._capture_geometry = self.geometry()
        self.snapshot_button.setEnabled(False)
        self.capture_button.setEnabled(False)
        self._set_status("SNIPPING")
        is_wsl, _wslg = detect_wsl_environment(os.environ)
        uses_windows_snipping = sys.platform == "win32" or is_wsl
        self._enter_capture_mode(host_managed=uses_windows_snipping)

        if uses_windows_snipping:
            QTimer.singleShot(350, self._begin_windows_region_capture)
            return

        QTimer.singleShot(
            350,
            lambda: self._run_task(
                "capture", lambda: self.runtime.capture_page(prefer_region=True)
            ),
        )

    def _enter_capture_mode(self, *, host_managed: bool = False) -> None:
        """Hide Qt; Windows/WSL use a real host-side marker to avoid Wayland recentering."""
        self.hide()
        if host_managed:
            # The PowerShell STA capture helper creates the 60px Win32 corner marker.
            # Do not create a WSLg top-level window: Wayland may recenter it.
            self._capture_mini = None
            return

        screen = self.screen() or QApplication.primaryScreen()
        available = screen.availableGeometry() if screen is not None else None
        mini = CaptureMiniWindow(self.windowIcon())
        self._capture_mini = mini
        if available is not None:
            mini.move(
                available.right() - mini.width() - 18,
                available.bottom() - mini.height() - 24,
            )
        mini.show()

    def _begin_windows_region_capture(self) -> None:
        """Run the native Windows desktop selector outside the Qt GUI thread."""
        is_wsl, _wslg = detect_wsl_environment(os.environ)
        self._run_task(
            "windows_region_capture",
            lambda: _capture_windows_region_path(convert_to_wsl=is_wsl),
        )

    def _restore_after_capture(self, *, reenable_actions: bool = True) -> None:
        self._drag_offset = None
        if reenable_actions:
            self.snapshot_button.setEnabled(True)
            self.capture_button.setEnabled(True)
        mini = self._capture_mini
        self._capture_mini = None
        if mini is not None:
            mini.close()
            mini.deleteLater()
        saved_geometry = self._capture_geometry
        self._capture_geometry = None
        self.setWindowState(Qt.WindowState.WindowNoState)
        self.showNormal()
        # Apply the saved geometry once, synchronously. A delayed correction can
        # race with and override the user's first drag after Snapshot.
        if saved_geometry is not None:
            self.setGeometry(saved_geometry)
        self.raise_()
        self.activateWindow()
        if self.pages.currentIndex() == 0:
            self.composer.setFocus()
        elif self.pages.currentIndex() == 1:
            self.reader_editor.setFocus()

    def _set_reader_content(self, extraction: dict[str, Any]) -> None:
        identifier = extraction.get("id")
        self._current_extraction_id = identifier if isinstance(identifier, int) else None
        self.reader_editor.setPlainText(str(extraction.get("markdown", "")))
        self._configure_ocr_action_buttons()
        data_url = extraction.get("image_data_url")
        self._current_image_data = data_url if isinstance(data_url, str) else None
        self.image_preview.setPixmap(QPixmap())
        if self._current_image_data and "," in self._current_image_data:
            try:
                encoded = self._current_image_data.split(",", 1)[1]
                image_bytes = base64.b64decode(encoded, validate=True)
                pixmap = QPixmap()
                if pixmap.loadFromData(image_bytes):
                    self.image_preview.setPixmap(
                        pixmap.scaled(
                            self.image_preview.size(),
                            Qt.AspectRatioMode.KeepAspectRatio,
                            Qt.TransformationMode.SmoothTransformation,
                        )
                    )
                    self.image_preview.setText("")
                    return
            except (ValueError, TypeError):
                pass
        self.image_preview.setText("Page loaded · image preview unavailable")

    def _ocr_is_available(self) -> bool:
        return bool(self._state.get("reader", {}).get("ocr", {}).get("available"))

    @staticmethod
    def _set_button_action(
        button: QPushButton,
        label: str,
        callback: Callable[[], None] | None,
        *,
        enabled: bool,
    ) -> None:
        with contextlib.suppress(RuntimeError, TypeError):
            button.clicked.disconnect()
        button.setText(label)
        button.setEnabled(enabled)
        if callback is not None and enabled:
            button.clicked.connect(lambda _checked=False, action=callback: action())

    def _configure_snapshot_read_button(self) -> None:
        button = self._snapshot_read_button
        if button is None:
            return
        if self._snapshot_text_ready:
            self._set_button_action(button, "Text ready ✓", None, enabled=False)
        elif self._ocr_install_in_progress:
            self._set_button_action(button, "Installing CPU OCR…", None, enabled=False)
        elif self._ocr_is_available():
            extraction_id = self._snapshot_attachment_extraction_id
            callback = (
                (lambda selected=extraction_id: self._start_ocr(selected))
                if isinstance(extraction_id, int)
                else None
            )
            self._set_button_action(
                button,
                "Read text" if callback is not None else "Unavailable",
                callback,
                enabled=callback is not None,
            )
        else:
            has_image = self._snapshot_attachment_extraction_id is not None
            self._set_button_action(
                button,
                "Install OCR (CPU)",
                self._install_ocr,
                enabled=has_image and not self._ocr_install_in_progress,
            )

    def _configure_ocr_action_buttons(self) -> None:
        if self._ocr_install_in_progress:
            self._set_button_action(self.ocr_button, "Installing CPU OCR…", None, enabled=False)
        elif self._ocr_is_available():
            self._set_button_action(
                self.ocr_button,
                "Run local OCR",
                self._run_ocr,
                enabled=self._current_extraction_id is not None,
            )
        else:
            self._set_button_action(
                self.ocr_button,
                "Install OCR (CPU)",
                self._install_ocr,
                enabled=True,
            )
        self._configure_snapshot_read_button()

    def _ocr_action(self) -> None:
        if self._ocr_is_available():
            self._run_ocr()
        else:
            self._install_ocr()

    def _install_ocr(self) -> None:
        if self._ocr_install_in_progress or self._closing:
            return
        self._ocr_install_in_progress = True
        self._set_status("INSTALLING OCR")
        self.reader_feedback.setText(
            "Installing CPU-only PyTorch and Pix2Text into the Python environment "
            "running L.A.R.P.Y. This may download several packages."
        )
        self._configure_ocr_action_buttons()
        self.chat_page_add_bubble(
            "assistant",
            "Setting up local CPU OCR in this L.A.R.P.Y. environment. "
            "You can keep using Chat while it installs.",
        )
        self._run_task("install_ocr", _install_ocr_cpu)

    def _start_ocr(self, extraction_id: int) -> None:
        if self._ocr_in_progress or self._closing:
            return
        self._ocr_in_progress = True
        self._ocr_cancel_requested = False
        self._set_page("chat")
        self.ocr_button.setEnabled(False)
        self.ocr_cancel_button.setVisible(True)
        if self._snapshot_read_button is not None:
            self._snapshot_read_button.setEnabled(False)
            self._snapshot_read_button.setText("Reading locally…")
        self._set_reader_status(
            "Loading local OCR model and reading this crop. First use may take a little while."
        )
        self._set_status("READING")
        self.chat_page_add_bubble(
            "assistant",
            "Reading the screenshot locally. This can take longer the first time; "
            "chat stays available, and you can cancel the read.",
        )

        def run_ocr() -> dict[str, Any]:
            if self._closing or self._ocr_cancel_requested:
                raise RuntimeError("Local OCR was cancelled.")
            return self.runtime.run_ocr(extraction_id)

        self._run_task("ocr", run_ocr)

    def _cancel_ocr(self) -> None:
        if not self._ocr_in_progress:
            return
        self._ocr_cancel_requested = True
        self._set_status("STOPPING OCR")
        self._set_reader_status("Stopping local OCR…")
        self.runtime.cancel_ocr()

    def _run_ocr(self) -> None:
        if self._current_extraction_id is None:
            self._set_reader_status("Import or capture an image first")
            return
        self._start_ocr(self._current_extraction_id)

    def _save_reader(self) -> None:
        if self._current_extraction_id is None:
            self._set_reader_status("Import or capture a page first")
            return
        identifier = self._current_extraction_id
        text = self.reader_editor.toPlainText()
        self._run_task("save_reader", lambda: self.runtime.save_extraction(identifier, text))

    def _send_reader(self, mode: str) -> None:
        if mode == "ask" and not self.reader_question.text().strip():
            self._set_reader_status("Enter a question before choosing Ask")
            self.reader_question.setFocus()
            return
        if self._current_extraction_id is None:
            self._set_reader_status("Import or capture a page first")
            return
        text = self.reader_editor.toPlainText().strip()
        if not text:
            self._set_reader_status("Run OCR or enter text before sending")
            return
        question = self.reader_question.text().strip() or None
        identifier = self._current_extraction_id

        def send() -> dict[str, Any]:
            self.runtime.update_extraction_markdown(identifier, text)
            return self.runtime.send_extraction(identifier, mode, question)

        self._run_task("send_reader", send)
        self._set_status("SENDING PAGE")

    def _set_reader_status(self, message: str) -> None:
        self.reader_status.setText("SNAPSHOT")
        self.reader_feedback.setText(message)

    def _test_connection(self) -> None:
        self.test_connection_button.setEnabled(False)
        self.connection_feedback.setText("Testing the configured model route…")
        self.connection_feedback.setStyleSheet(f"color:{PALETTE['muted']};")
        self._run_task("test_connection", self.runtime.test_connection)

    def _change_api_key(self) -> None:
        value, accepted = QInputDialog.getText(
            self,
            "Update API key",
            "TokenRouter API key",
            QLineEdit.EchoMode.Password,
        )
        if not accepted or not value.strip():
            return
        try:
            _write_user_api_key(value.strip())
            os.environ["LARPY_API_KEY"] = value.strip()
            self.settings = replace(self.settings, api_key=value.strip())
            self.runtime.shutdown()
            self.runtime = _build_runtime(self.settings)
            self.runtime.start()
            self.runtime.set_emit(self.signals.backend_event.emit)
            self._run_task("bootstrap", self.runtime.bootstrap)
            self.settings_key_state.setText("API key saved · user config")
            self._set_status("KEY UPDATED")
        except Exception as exc:  # noqa: BLE001 - show concise setup error
            QMessageBox.warning(self, "Could not update API key", str(exc))

    def _toggle_expand(self) -> None:
        self.resize(840, 740) if self.width() < 700 else self.resize(420, 640)

    def _set_status(self, status: str) -> None:
        self.status_label.setToolTip(status)
        normalized = status.lower()
        compact = {
            "NEEDS ATTENTION": "CHECK",
            "CHECK STORAGE": "DB ISSUE",
            "SENDING": "SEND",
            "SENDING PAGE": "SEND",
            "STOP THE CURRENT REPLY FIRST": "BUSY",
            "KEY UPDATED": "KEY OK",
        }.get(status, status)
        self.status_label.setText(compact)
        if "error" in normalized or "attention" in normalized or "storage" in normalized:
            self.status_label.setStyleSheet("color:#e59aaa;font-size:10px;font-weight:800;")
        elif any(
            state in normalized for state in ("think", "work", "send", "reading", "stopping ocr")
        ):
            self.status_label.setStyleSheet("color:#c5b2e8;font-size:10px;font-weight:800;")
        else:
            self.status_label.setStyleSheet("color:#9289a3;font-size:10px;font-weight:750;")

    def _topbar_mouse_press(self, event: Any) -> None:
        if event.button() == Qt.MouseButton.LeftButton:
            handle = self.windowHandle()
            if handle is not None:
                try:
                    if handle.startSystemMove():
                        self._drag_offset = None
                        event.accept()
                        return
                except (AttributeError, RuntimeError):
                    pass
            self._drag_offset = event.globalPosition().toPoint() - self.frameGeometry().topLeft()

    def _topbar_mouse_move(self, event: Any) -> None:
        if self._drag_offset is not None and event.buttons() & Qt.MouseButton.LeftButton:
            self.move(event.globalPosition().toPoint() - self._drag_offset)

    def _topbar_mouse_release(self, event: Any) -> None:
        if event.button() == Qt.MouseButton.LeftButton:
            self._drag_offset = None

    def closeEvent(self, event: Any) -> None:  # noqa: N802 - Qt override
        if self._allow_close:
            event.accept()
            return

        event.ignore()
        if not self._closing:
            self._closing = True
            if self._ocr_in_progress:
                self._cancel_ocr()
            self._set_status("CLOSING")
        if not self._workers:
            QTimer.singleShot(0, self._finish_close_if_ready)

    def _finish_close_if_ready(self) -> None:
        if self._allow_close or not self._closing or self._workers or self._close_finalizing:
            return
        self._close_finalizing = True
        self.runtime.shutdown()
        self._allow_close = True
        self.close()


def _has_graphical_display() -> bool:
    if sys.platform in ("win32", "darwin"):
        return True
    return bool(os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"))


def run_from_environment(argv: list[str] | None = None) -> int:
    """Load per-user config, request a key on first launch, and run the Qt UI."""
    try:
        _load_user_environment()
    except LarpyError as exc:
        print(f"Configuration error: {exc}", file=sys.stderr)
        return 2

    try:
        settings = Settings.from_env()
    except ConfigError as exc:
        missing_key = "LARPY_API_KEY is not set" in str(exc)
        if not missing_key or not _has_graphical_display():
            print(f"Configuration error: {exc}", file=sys.stderr)
            if missing_key:
                print(
                    "On a desktop, launch L.A.R.P.Y. to enter your key. "
                    "For headless use, set LARPY_API_KEY or add it to ~/.larpy/.env.",
                    file=sys.stderr,
                )
            return 2
        settings = None

    if not _has_graphical_display():
        print(
            "Desktop UI unavailable: no graphical display detected. "
            "Run larpy --tui for the terminal interface.",
            file=sys.stderr,
        )
        return 1

    try:
        existing_app = QApplication.instance()
        if existing_app is None:
            app = QApplication(argv or sys.argv)
        elif isinstance(existing_app, QApplication):
            app = existing_app
        else:
            raise RuntimeError("A non-GUI Qt application already exists.")
    except ImportError as exc:
        print(
            "The native desktop UI requires PySide6 Essentials. "
            "Install it with python -m pip install -e .",
            file=sys.stderr,
        )
        print(str(exc), file=sys.stderr)
        return 1

    app.setApplicationName("L.A.R.P.Y.")
    app.setOrganizationName("L.A.R.P.Y.")
    app.setStyle("Fusion")
    app.setStyleSheet(APP_STYLE)

    if settings is None:
        dialog = ApiKeyDialog()
        if dialog.exec() != QDialog.DialogCode.Accepted:
            return 0
        key = dialog.api_key()
        if not key:
            QMessageBox.warning(dialog, "API key required", "Paste a valid TokenRouter API key.")
            return 2
        try:
            _write_user_api_key(key)
            os.environ["LARPY_API_KEY"] = key
            settings = Settings.from_env()
        except (OSError, ValueError, ConfigError) as exc:
            QMessageBox.critical(dialog, "Setup failed", str(exc))
            return 2

    try:
        window = CompanionWindow(settings)
    except Exception as exc:  # noqa: BLE001 - startup failure should be actionable
        message = _record_exception("desktop startup", exc)
        QMessageBox.critical(None, "L.A.R.P.Y. could not start", message)
        return 1
    window.show()
    return app.exec()


def main() -> int:
    return run_from_environment()


__all__ = ["CompanionWindow", "main", "run_from_environment"]
