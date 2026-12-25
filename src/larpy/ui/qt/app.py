"""Native PySide6 desktop companion for L.A.R.P.Y.

The UI is composed entirely of Qt widgets. It does not embed a browser, WebView,
JavaScript frontend, or remote UI. The existing Python services remain the
source of truth for provider calls, local storage, capture, and OCR.
"""

from __future__ import annotations

import base64
import os
import sys
import traceback
from dataclasses import replace
from pathlib import Path
from typing import Any, Callable

from larpy import __version__
from larpy.capture import CaptureStore, create_capture_manager
from larpy.config import Settings, load_env_file
from larpy.conversation.service import ConversationService
from larpy.errors import ConfigError, LarpyError
from larpy.extraction.ocr import OcrService, create_ocr_service
from larpy.providers import create_provider
from larpy.reader import ReaderService
from larpy.storage.sqlite import SQLiteConversationStore
from larpy.ui.desktop.controller import DesktopRuntime, RuntimeInfo

from PySide6.QtCore import QPoint, QRectF, QRunnable, Qt, QThreadPool, QTimer, Signal, QObject
from PySide6.QtGui import QColor, QIcon, QPainter, QPen, QPixmap, QRadialGradient
from PySide6.QtWidgets import (
    QApplication,
    QDialog,
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QScrollArea,
    QSizePolicy,
    QStackedWidget,
    QTextBrowser,
    QVBoxLayout,
    QWidget,
    QFileDialog,
)

PALETTE = {
    "bg": "#0d1113",
    "surface": "#141a1d",
    "surface_2": "#192226",
    "surface_3": "#202b2f",
    "line": "#283438",
    "text": "#eef1e8",
    "muted": "#929d98",
    "soft": "#c0c8bf",
    "accent": "#d3ee86",
    "accent_ink": "#182016",
    "orange": "#e9a777",
    "danger": "#df7777",
}

APP_STYLE = """
* { font-family: "Segoe UI", "Inter", sans-serif; }
QWidget { color: #eef1e8; font-size: 13px; }
QFrame#shell { background: #0d1113; border: 1px solid #29363a; border-radius: 22px; }
QFrame#topbar { background: transparent; border: 0; }
QLabel { background: transparent; }
QLabel#brand { color: #eef1e8; font-size: 13px; font-weight: 800; letter-spacing: 2px; }
QLabel#eyebrow { color: #a4b16f; font-size: 10px; font-weight: 800; letter-spacing: 2px; }
QLabel#hero { color: #f0f2e9; font-size: 28px; font-weight: 750; }
QLabel#muted { color: #929d98; }
QLabel#status { color: #d3ee86; background: #222c20; border: 1px solid #3c4b31;
    border-radius: 10px; padding: 5px 9px; font-size: 10px; font-weight: 800; }
QLabel#section-title { color: #dce2d8; font-size: 11px; font-weight: 800; letter-spacing: 1.5px; }
QPushButton { color: #e8eee7; background: #1a2327; border: 1px solid #2b393d;
    border-radius: 12px; padding: 10px 13px; font-weight: 650; }
QPushButton:hover { background: #243136; border-color: #50615d; }
QPushButton:pressed { background: #11191c; }
QPushButton:disabled { color: #68736e; background: #151b1e; border-color: #222b2e; }
QPushButton#primary { color: #182016; background: #d3ee86; border: 1px solid #d3ee86; font-weight: 800; }
QPushButton#primary:hover { background: #e0f6a0; border-color: #e0f6a0; }
QPushButton#quiet { color: #c1cbc4; background: transparent; border-color: transparent; }
QPushButton#quiet:hover { background: #202a2e; border-color: #2f3b3e; }
QPushButton#window-control { color: #aab4ae; background: transparent; border: 0; border-radius: 8px;
    min-width: 28px; max-width: 28px; min-height: 27px; max-height: 27px; padding: 0; }
QPushButton#window-control:hover { background: #263135; color: #fff; }
QPushButton#close-control:hover { background: #8d3939; color: #fff; }
QPushButton#nav { color: #84908a; background: transparent; border: 0; border-radius: 10px;
    padding: 8px 12px; font-size: 11px; font-weight: 700; }
QPushButton#nav[active="true"] { color: #d3ee86; background: #202a22; }
QPushButton#tile { text-align: left; background: #151d20; border: 1px solid #2b373a;
    border-radius: 16px; padding: 15px; min-height: 88px; }
QPushButton#tile:hover { background: #1b2729; border-color: #596c59; }
QPushButton#tile-primary { text-align: left; color: #1b2419; background: #d3ee86;
    border: 1px solid #d3ee86; border-radius: 17px; padding: 16px; min-height: 112px; }
QPushButton#tile-primary:hover { background: #e0f6a0; }
QLineEdit, QPlainTextEdit { color: #edf1e9; background: #101719; border: 1px solid #2b383b;
    border-radius: 12px; padding: 10px; selection-background-color: #657f43; }
QLineEdit:focus, QPlainTextEdit:focus { border-color: #9ebd67; }
QTextBrowser { color: #e8eee7; background: transparent; border: 0; padding: 0; }
QScrollArea { border: 0; background: transparent; }
QScrollBar:vertical { width: 7px; background: transparent; margin: 3px; }
QScrollBar::handle:vertical { background: #39474a; border-radius: 3px; min-height: 24px; }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0; }
QFrame#card { background: #141c1f; border: 1px solid #2a373a; border-radius: 16px; }
QFrame#message-user { background: #202b2f; border: 1px solid #334246; border-radius: 14px; }
QFrame#message-assistant { background: #141c1f; border: 1px solid #263438; border-radius: 14px; }
QFrame#preview { background: #111719; border: 1px dashed #465653; border-radius: 14px; }
QLabel#small { color: #9ba79f; font-size: 11px; }
QMessageBox { background: #141a1d; color: #eef1e8; }
QMessageBox QLabel { color: #eef1e8; min-width: 360px; }
QMessageBox QPushButton { color: #eef1e8; background: #202b2f; border: 1px solid #40504d;
    border-radius: 9px; padding: 8px 18px; min-width: 72px; }
QMessageBox QPushButton:hover { background: #2b393d; }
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
        return f"{summary}\n\nThe full traceback could not be saved; run L.A.R.P.Y. from a terminal."


def _write_user_api_key(api_key: str) -> Path:
    key = api_key.strip()
    if not key or any(ch.isspace() for ch in key):
        raise ValueError("The API key must be non-empty and contain no whitespace.")
    path = _user_env_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    lines: list[str] = []
    if path.exists():
        lines = [
            line for line in path.read_text(encoding="utf-8").splitlines()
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


class OrbMascot(QWidget):
    """L.A.R.P.Y.'s abstract orbital-lens character, drawn with native QPainter."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setMinimumSize(88, 88)
        self.setMaximumSize(112, 112)
        self._phase = 0.0
        self._state = "idle"
        self._timer = QTimer(self)
        self._timer.timeout.connect(self._advance)
        self._timer.start(45)

    def set_state(self, state: str) -> None:
        normalized = state if state in {"idle", "thinking", "speaking", "error", "offline"} else "idle"
        if normalized != self._state:
            self._state = normalized
            self.update()

    def _advance(self) -> None:
        speed = 3.8 if self._state == "thinking" else 2.2 if self._state == "speaking" else 0.8
        self._phase = (self._phase + speed) % 360.0
        self.update()

    def paintEvent(self, _event: Any) -> None:  # noqa: N802 - Qt override
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        side = min(self.width(), self.height())
        cx, cy = self.width() / 2.0, self.height() / 2.0
        radius = side * 0.36

        accent = {
            "idle": QColor("#d3ee86"),
            "thinking": QColor("#e9a777"),
            "speaking": QColor("#d3ee86"),
            "error": QColor("#df7777"),
            "offline": QColor("#84908a"),
        }[self._state]
        aura = QRadialGradient(cx, cy, radius * 1.55)
        aura.setColorAt(0.0, QColor(accent.red(), accent.green(), accent.blue(), 48))
        aura.setColorAt(0.55, QColor(accent.red(), accent.green(), accent.blue(), 20))
        aura.setColorAt(1.0, QColor(13, 17, 19, 0))
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(aura)
        painter.drawEllipse(QRectF(cx - radius * 1.55, cy - radius * 1.55, radius * 3.1, radius * 3.1))

        painter.setBrush(Qt.BrushStyle.NoBrush)
        painter.setPen(QPen(QColor("#40524a"), 1.2))
        painter.drawEllipse(QRectF(cx - radius * 1.08, cy - radius * 1.08, radius * 2.16, radius * 2.16))
        painter.save()
        painter.translate(cx, cy)
        painter.rotate(self._phase)
        painter.setPen(QPen(accent, 2.0, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        painter.drawArc(QRectF(-radius * 1.3, -radius * 1.3, radius * 2.6, radius * 2.6), 12 * 16, 108 * 16)
        painter.setPen(QPen(QColor("#e9a777"), 1.7, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        painter.drawArc(QRectF(-radius * 1.3, -radius * 1.3, radius * 2.6, radius * 2.6), 198 * 16, 42 * 16)
        painter.restore()

        core_gradient = QRadialGradient(cx - radius * 0.25, cy - radius * 0.28, radius * 1.6)
        core_gradient.setColorAt(0.0, QColor("#34463b"))
        core_gradient.setColorAt(0.7, QColor("#17211f"))
        core_gradient.setColorAt(1.0, QColor("#0b1011"))
        painter.setPen(QPen(QColor("#71865b"), 1.0))
        painter.setBrush(core_gradient)
        painter.drawEllipse(QRectF(cx - radius * 0.82, cy - radius * 0.82, radius * 1.64, radius * 1.64))
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(accent)
        painter.drawEllipse(QRectF(cx - radius * 0.27, cy - radius * 0.16, radius * 0.54, radius * 0.43))
        painter.setBrush(QColor("#152019"))
        painter.drawEllipse(QRectF(cx - radius * 0.07, cy - radius * 0.11, radius * 0.14, radius * 0.22))
        painter.setBrush(QColor("#f0f6d5"))
        painter.drawEllipse(QRectF(cx - radius * 0.19, cy - radius * 0.21, radius * 0.09, radius * 0.09))
        painter.end()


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
        if (
            event.key() in (Qt.Key.Key_Return, Qt.Key.Key_Enter)
            and not event.modifiers() & Qt.KeyboardModifier.ShiftModifier
        ):
            self.send_requested.emit()
            return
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
        self._stream_text = ""
        self._stream_browser: QTextBrowser | None = None
        self._current_extraction_id: int | None = None
        self._current_image_data: str | None = None
        self._state: dict[str, Any] = {}

        self.setWindowTitle("L.A.R.P.Y.")
        self.setWindowFlags(Qt.WindowType.FramelessWindowHint | Qt.WindowType.Window)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.resize(456, 740)
        self.setMinimumSize(420, 650)
        self.setMaximumSize(1060, 900)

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
        self.home_page = self._build_home_page()
        self.chat_page = self._build_chat_page()
        self.reader_page = self._build_reader_page()
        self.settings_page = self._build_settings_page()
        for page in (self.home_page, self.chat_page, self.reader_page, self.settings_page):
            self.pages.addWidget(page)
        root.addWidget(self.pages, 1)
        root.addWidget(self._build_navbar())
        self.setStyleSheet(APP_STYLE)
        self._set_page("home")
        self._run_task("bootstrap", self.runtime.bootstrap)
        self._run_task("extractions", self.runtime.list_extractions)

    def _build_topbar(self) -> QWidget:
        bar = QFrame()
        bar.setObjectName("topbar")
        layout = QHBoxLayout(bar)
        layout.setContentsMargins(3, 0, 3, 7)
        layout.setSpacing(8)
        dot = QLabel("◈")
        dot.setStyleSheet("color:#d3ee86;font-size:18px;font-weight:900;")
        brand = QLabel("L.A.R.P.Y.")
        brand.setObjectName("brand")
        self.status_label = QLabel("STARTING")
        self.status_label.setObjectName("status")
        layout.addWidget(dot)
        layout.addWidget(brand)
        layout.addStretch(1)
        layout.addWidget(self.status_label)
        new_chat = QPushButton("＋")
        new_chat.setObjectName("window-control")
        new_chat.setToolTip("Start a new conversation")
        new_chat.clicked.connect(self._new_conversation)
        layout.addWidget(new_chat)
        pin = QPushButton("⌖")
        pin.setObjectName("window-control")
        pin.setToolTip("Keep L.A.R.P.Y. above other windows")
        pin.setCheckable(True)
        pin.toggled.connect(self._toggle_on_top)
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
        layout.addWidget(pin)
        layout.addWidget(minimize)
        layout.addWidget(expand)
        layout.addWidget(close)
        bar.mousePressEvent = self._topbar_mouse_press  # type: ignore[method-assign]
        bar.mouseMoveEvent = self._topbar_mouse_move  # type: ignore[method-assign]
        return bar

    def _build_navbar(self) -> QWidget:
        bar = QFrame()
        layout = QHBoxLayout(bar)
        layout.setContentsMargins(4, 5, 4, 0)
        layout.setSpacing(4)
        self.nav_buttons: dict[str, QPushButton] = {}
        for page, label in (
            ("home", "⌂  HOME"),
            ("chat", "◌  CHAT"),
            ("reader", "▤  READER"),
            ("settings", "⚙  SETTINGS"),
        ):
            button = QPushButton(label)
            button.setObjectName("nav")
            button.setProperty("active", page == "home")
            button.clicked.connect(lambda _checked=False, target=page: self._set_page(target))
            self.nav_buttons[page] = button
            layout.addWidget(button, 1)
        return bar

    def _build_home_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(5, 7, 5, 2)
        layout.setSpacing(14)

        hero = QHBoxLayout()
        copy = QVBoxLayout()
        eyebrow = QLabel("PERSONAL DESKTOP COMPANION")
        eyebrow.setObjectName("eyebrow")
        headline = QLabel("See more.\nUnderstand faster.")
        headline.setObjectName("hero")
        headline.setWordWrap(True)
        subtitle = QLabel("Your pages, ideas and problems — in one focused workspace.")
        subtitle.setObjectName("muted")
        subtitle.setWordWrap(True)
        copy.addWidget(eyebrow)
        copy.addWidget(headline)
        copy.addWidget(subtitle)
        copy.addStretch(1)
        hero.addLayout(copy, 1)
        self.mascot = OrbMascot()
        hero.addWidget(self.mascot)
        layout.addLayout(hero)

        reader_tile = QPushButton()
        reader_tile.setObjectName("tile-primary")
        reader_tile.setCursor(Qt.CursorShape.PointingHandCursor)
        reader_layout = QVBoxLayout(reader_tile)
        reader_layout.setContentsMargins(4, 1, 4, 1)
        reader_layout.setSpacing(4)
        reader_tag = QLabel("01  /  THE READER")
        reader_tag.setStyleSheet("color:#485b30;font-size:10px;font-weight:900;letter-spacing:1.5px;")
        reader_title = QLabel("Turn a page into understanding  ↗")
        reader_title.setStyleSheet("color:#182016;font-size:17px;font-weight:850;")
        reader_desc = QLabel("Capture a textbook, equation or error. Extract it locally, then study it.")
        reader_desc.setStyleSheet("color:#39462e;font-size:11px;")
        reader_desc.setWordWrap(True)
        reader_layout.addWidget(reader_tag)
        reader_layout.addWidget(reader_title)
        reader_layout.addWidget(reader_desc)
        reader_tile.clicked.connect(lambda: self._set_page("reader"))
        layout.addWidget(reader_tile)

        secondary = QHBoxLayout()
        chat_tile = QPushButton()
        chat_tile.setObjectName("tile")
        chat_tile.setCursor(Qt.CursorShape.PointingHandCursor)
        chat_box = QVBoxLayout(chat_tile)
        chat_box.setContentsMargins(2, 0, 2, 0)
        chat_box.addWidget(QLabel("02  /  THINK TOGETHER"))
        chat_title = QLabel("Ask L.A.R.P.Y.")
        chat_title.setStyleSheet("font-size:16px;font-weight:800;color:#eef1e8;")
        chat_box.addWidget(chat_title)
        chat_hint = QLabel("Reason, plan, debug and learn.")
        chat_hint.setObjectName("small")
        chat_box.addWidget(chat_hint)
        chat_tile.clicked.connect(lambda: self._set_page("chat"))
        secondary.addWidget(chat_tile, 1)

        study_tile = QPushButton()
        study_tile.setObjectName("tile")
        study_tile.setCursor(Qt.CursorShape.PointingHandCursor)
        study_box = QVBoxLayout(study_tile)
        study_box.setContentsMargins(2, 0, 2, 0)
        study_box.addWidget(QLabel("03  /  STUDY MODE"))
        study_title = QLabel("Work through maths")
        study_title.setStyleSheet("font-size:15px;font-weight:800;color:#eef1e8;")
        study_box.addWidget(study_title)
        study_hint = QLabel("Explain · Solve · Quiz")
        study_hint.setObjectName("small")
        study_box.addWidget(study_hint)
        study_tile.clicked.connect(lambda: self._set_page("reader"))
        secondary.addWidget(study_tile, 1)
        layout.addLayout(secondary)

        recent_header = QHBoxLayout()
        recent_title = QLabel("RECENT SESSIONS")
        recent_title.setObjectName("section-title")
        self.recent_hint = QLabel("LOCAL HISTORY")
        self.recent_hint.setObjectName("small")
        recent_header.addWidget(recent_title)
        recent_header.addStretch(1)
        recent_header.addWidget(self.recent_hint)
        layout.addLayout(recent_header)
        self.recent_container = QWidget()
        self.recent_layout = QVBoxLayout(self.recent_container)
        self.recent_layout.setContentsMargins(0, 0, 0, 0)
        self.recent_layout.setSpacing(5)
        layout.addWidget(self.recent_container, 1)
        self._render_recent([])
        return page

    def _build_chat_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(3, 6, 3, 2)
        layout.setSpacing(9)
        heading = QHBoxLayout()
        back = QPushButton("‹  DESK")
        back.setObjectName("quiet")
        back.clicked.connect(lambda: self._set_page("home"))
        title = QLabel("Conversation")
        title.setStyleSheet("font-size:17px;font-weight:800;")
        self.chat_model_label = QLabel(self.settings.model)
        self.chat_model_label.setObjectName("small")
        heading.addWidget(back)
        heading.addWidget(title)
        heading.addStretch(1)
        heading.addWidget(self.chat_model_label)
        layout.addLayout(heading)

        self.chat_scroll = QScrollArea()
        self.chat_scroll.setWidgetResizable(True)
        self.chat_scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.chat_messages = QWidget()
        self.chat_messages_layout = QVBoxLayout(self.chat_messages)
        self.chat_messages_layout.setContentsMargins(2, 4, 2, 4)
        self.chat_messages_layout.setSpacing(9)
        self.chat_messages_layout.addStretch(1)
        self.chat_scroll.setWidget(self.chat_messages)
        layout.addWidget(self.chat_scroll, 1)

        composer_card = QFrame()
        composer_card.setObjectName("card")
        composer_layout = QVBoxLayout(composer_card)
        composer_layout.setContentsMargins(10, 9, 10, 9)
        composer_layout.setSpacing(8)
        self.composer = ComposerEdit()
        self.composer.setPlaceholderText("Ask, reason, plan, debug…")
        self.composer.setFixedHeight(76)
        self.composer.send_requested.connect(self._send_chat)
        composer_layout.addWidget(self.composer)
        controls = QHBoxLayout()
        reader_button = QPushButton("▤  Reader")
        reader_button.setObjectName("quiet")
        reader_button.clicked.connect(lambda: self._set_page("reader"))
        self.chat_send_button = QPushButton("Send  ↗")
        self.chat_send_button.setObjectName("primary")
        self.chat_send_button.clicked.connect(self._send_chat)
        self.chat_stop_button = QPushButton("Stop")
        self.chat_stop_button.setVisible(False)
        self.chat_stop_button.clicked.connect(self._cancel_chat)
        controls.addWidget(reader_button)
        controls.addStretch(1)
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
        back = QPushButton("‹  DESK")
        back.setObjectName("quiet")
        back.clicked.connect(lambda: self._set_page("home"))
        title = QLabel("Reader")
        title.setStyleSheet("font-size:17px;font-weight:800;")
        self.reader_status = QLabel("LOCAL · PRIVATE")
        self.reader_status.setObjectName("status")
        heading.addWidget(back)
        heading.addWidget(title)
        heading.addStretch(1)
        heading.addWidget(self.reader_status)
        layout.addLayout(heading)

        image_actions = QHBoxLayout()
        open_button = QPushButton("＋  Import image")
        open_button.clicked.connect(self._import_image)
        self.capture_button = QPushButton("▣  Capture screen")
        self.capture_button.setToolTip("Windows: select a screen region. WSLg cannot capture Windows-host apps.")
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
        editor_title = QLabel("EXTRACTED TEXT  /  LATEX")
        editor_title.setObjectName("section-title")
        self.ocr_button = QPushButton("Run local OCR")
        self.ocr_button.clicked.connect(self._run_ocr)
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
        for index, (label, mode) in enumerate((
            ("Explain", "explain"),
            ("Math tutor", "math_tutor"),
            ("Solve", "solve"),
            ("Study notes", "notes"),
            ("Quiz", "quiz"),
            ("Ask", "ask"),
        )):
            button = QPushButton(label)
            button.setObjectName("primary" if mode in ("explain", "math_tutor") else "tile")
            button.clicked.connect(lambda _checked=False, selected=mode: self._send_reader(selected))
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
        back = QPushButton("‹  DESK")
        back.setObjectName("quiet")
        back.clicked.connect(lambda: self._set_page("home"))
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
            "For WSLg, import an image instead of capturing a Windows application."
        )
        limits.setObjectName("small")
        limits.setWordWrap(True)
        layout.addWidget(limits)
        layout.addStretch(1)
        return page

    def _set_page(self, name: str) -> None:
        mapping = {"home": 0, "chat": 1, "reader": 2, "settings": 3}
        self.pages.setCurrentIndex(mapping[name])
        for page, button in self.nav_buttons.items():
            button.setProperty("active", page == name)
            button.style().unpolish(button)
            button.style().polish(button)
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

    def _task_succeeded(self, name: str, result: Any) -> None:
        if name == "bootstrap":
            self._apply_state(result)
            startup_error = result.get("startup_error")
            ocr_state = result.get("reader", {}).get("ocr", {})
            ocr_available = bool(ocr_state.get("available"))
            self.ocr_button.setEnabled(ocr_available)
            if not ocr_available:
                self.reader_feedback.setText(
                    str(ocr_state.get("reason") or "Local OCR is not installed.")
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
        elif name == "extractions":
            records = result.get("extractions", [])
            if records:
                self.recent_hint.setText(f"{len(records)} SAVED PAGES")
        elif name in ("import", "capture", "ocr", "save_reader"):
            if name == "capture":
                self._restore_after_capture()
            if result.get("cancelled"):
                self._set_reader_status("Capture cancelled")
                return
            extraction = result.get("extraction") or result
            self._set_reader_content(extraction)
            if name == "import":
                self._set_reader_status("Image loaded · run local OCR")
            elif name == "capture":
                self._set_reader_status("Capture ready · run local OCR")
            elif name == "ocr":
                self.ocr_button.setEnabled(True)
                self._set_reader_status("OCR complete · review the extracted text")
            else:
                self._set_reader_status("Page saved locally")
        elif name == "send_reader":
            self._set_page("chat")
            self._set_status("WORKING")
        elif name == "test_connection":
            self.test_connection_button.setEnabled(True)
            success = result.get("status") == "ok" or bool(result.get("success", result.get("ok", False)))
            if success:
                message = (
                    f"Connected to {result.get('model', self.settings.model)} "
                    f"in {result.get('latency_ms', '?')} ms."
                )
            else:
                message = (
                    result.get("message")
                    or result.get("detail")
                    or "Provider connection failed."
                )
            self.connection_feedback.setText(str(message))
            self.connection_feedback.setStyleSheet(
                f"color:{PALETTE['accent'] if success else PALETTE['danger']};"
            )
            self._set_status("CONNECTED" if success else "API ERROR")
        elif name == "load_conversation":
            self._apply_state(result)
            self._set_page("chat")
        elif name == "new_conversation":
            self._apply_state(result)
            self.chat_page_clear()
            self._set_page("chat")
        elif name == "start_turn":
            self._set_page("chat")
        elif name == "cancel_turn":
            self._set_status("STOPPED")

    def _task_failed(self, name: str, message: str) -> None:
        self._set_status("NEEDS ATTENTION")
        if name == "test_connection":
            self.test_connection_button.setEnabled(True)
            self.connection_feedback.setText(message)
            self.connection_feedback.setStyleSheet(f"color:{PALETTE['danger']};")
        elif name == "ocr":
            self.ocr_button.setEnabled(True)
            self._set_reader_status(message)
        elif name in ("import", "capture"):
            if name == "capture":
                self._restore_after_capture()
            self._set_reader_status(message)
        elif name == "bootstrap":
            QMessageBox.critical(self, "L.A.R.P.Y. could not start", message)
        else:
            self.reader_feedback.setText(message)

    def _apply_state(self, payload: dict[str, Any]) -> None:
        self._state = payload
        self.chat_model_label.setText(str(payload.get("model", self.settings.model)))
        self._render_recent(payload.get("conversations", []))
        messages = payload.get("messages", [])
        self.chat_page_render(messages)

    def _render_recent(self, conversations: list[dict[str, Any]]) -> None:
        while self.recent_layout.count():
            item = self.recent_layout.takeAt(0)
            widget = item.widget()
            if widget is not None:
                widget.deleteLater()
        if not conversations:
            empty = QLabel("No sessions yet. Start with a page or a question.")
            empty.setObjectName("small")
            self.recent_layout.addWidget(empty)
            return
        for item in conversations[:3]:
            title = str(item.get("title") or "Untitled session")
            identifier = item.get("id")
            button = QPushButton(f"↗   {title}")
            button.setObjectName("quiet")
            button.setToolTip("Open this local conversation")
            if isinstance(identifier, int):
                button.clicked.connect(
                    lambda _checked=False, selected=identifier: self._load_conversation(selected)
                )
            self.recent_layout.addWidget(button)

    def _on_backend_event(self, event: dict[str, Any]) -> None:
        event_type = event.get("type")
        if event_type == "turn_started":
            self._streaming = True
            self._stream_text = ""
            self._stream_browser = self.chat_page_add_bubble("assistant", "")
            self.chat_send_button.setVisible(False)
            self.chat_stop_button.setVisible(True)
            self._set_status("THINKING")
            self._set_page("chat")
        elif event_type == "text_delta":
            self._stream_text += str(event.get("text", ""))
            if self._stream_browser is not None:
                self._stream_browser.setMarkdown(self._stream_text)
                self._scroll_chat_to_bottom()
        elif event_type == "turn_complete":
            self._streaming = False
            self.chat_send_button.setVisible(True)
            self.chat_stop_button.setVisible(False)
            self._stream_browser = None
            self._apply_state(event)
            self._set_status("READY")
        elif event_type == "turn_error":
            self._streaming = False
            self.chat_send_button.setVisible(True)
            self.chat_stop_button.setVisible(False)
            if self._stream_browser is not None and not self._stream_text:
                self._stream_browser.setPlainText(str(event.get("message", "The request failed.")))
            self._stream_browser = None
            self._set_status("API ERROR")
        elif event_type == "turn_cancelled":
            self._streaming = False
            self.chat_send_button.setVisible(True)
            self.chat_stop_button.setVisible(False)
            if self._stream_browser is not None and not self._stream_text:
                self._stream_browser.setPlainText("Generation stopped.")
            self._stream_browser = None
            self._set_status("STOPPED")
        elif event_type == "reader_ocr_started":
            self._set_reader_status("Reading page locally…")
        elif event_type == "reader_ocr_error":
            self._set_reader_status(str(event.get("message", "OCR failed.")))

    def chat_page_add_bubble(self, role: str, content: str) -> QTextBrowser:
        frame = QFrame()
        frame.setObjectName("message-user" if role == "user" else "message-assistant")
        row = QHBoxLayout(frame)
        row.setContentsMargins(9, 8, 9, 8)
        browser = QTextBrowser()
        browser.setOpenExternalLinks(False)
        browser.setFrameShape(QFrame.Shape.NoFrame)
        browser.setMinimumWidth(240)
        browser.setMaximumHeight(330)
        if role == "user":
            browser.setPlainText(content)
            row.addStretch(1)
            row.addWidget(browser, 4)
        else:
            browser.setMarkdown(content)
            row.addWidget(browser, 4)
            row.addStretch(1)
        self.chat_messages_layout.insertWidget(max(0, self.chat_messages_layout.count() - 1), frame)
        return browser

    def chat_page_render(self, messages: list[dict[str, Any]]) -> None:
        while self.chat_messages_layout.count():
            item = self.chat_messages_layout.takeAt(0)
            widget = item.widget()
            if widget is not None:
                widget.deleteLater()
        for message in messages:
            role = str(message.get("role", "assistant"))
            content = str(message.get("content", ""))
            if role in ("user", "assistant") and content:
                self.chat_page_add_bubble(role, content)
        self.chat_messages_layout.addStretch(1)
        self._scroll_chat_to_bottom()

    def chat_page_clear(self) -> None:
        self.chat_page_render([])

    def _scroll_chat_to_bottom(self) -> None:
        def scroll() -> None:
            bar = self.chat_scroll.verticalScrollBar()
            bar.setValue(bar.maximum())
        QTimer.singleShot(20, scroll)

    def _send_chat(self) -> None:
        text = self.composer.toPlainText().strip()
        if not text or self._streaming:
            return
        self.composer.clear()
        self.chat_page_add_bubble("user", text)
        self._run_task("start_turn", lambda: self.runtime.start_turn(text))
        self._set_status("SENDING")

    def _cancel_chat(self) -> None:
        if self._streaming:
            self._run_task("cancel_turn", self.runtime.cancel_turn)

    def _new_conversation(self) -> None:
        if self._streaming:
            self._set_status("STOP THE CURRENT REPLY FIRST")
            return
        self._run_task("new_conversation", self.runtime.new_conversation)

    def _load_conversation(self, conversation_id: int) -> None:
        self._run_task("load_conversation", lambda: self.runtime.load_conversation(conversation_id))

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
        self._set_reader_status("Preparing a clean screen capture…")
        self.hide()
        QTimer.singleShot(
            240,
            lambda: self._run_task(
                "capture", lambda: self.runtime.capture_page(prefer_region=True)
            ),
        )

    def _restore_after_capture(self) -> None:
        self.show()
        self.raise_()
        self.activateWindow()

    def _set_reader_content(self, extraction: dict[str, Any]) -> None:
        identifier = extraction.get("id")
        self._current_extraction_id = identifier if isinstance(identifier, int) else None
        self.reader_editor.setPlainText(str(extraction.get("markdown", "")))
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

    def _run_ocr(self) -> None:
        if self._current_extraction_id is None:
            self._set_reader_status("Import or capture an image first")
            return
        self.ocr_button.setEnabled(False)
        identifier = self._current_extraction_id
        self._run_task("ocr", lambda: self.runtime.run_ocr(identifier))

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
        self.reader_status.setText("READER")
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

    def _toggle_on_top(self, checked: bool) -> None:
        self.setWindowFlag(Qt.WindowType.WindowStaysOnTopHint, checked)
        self.show()

    def _toggle_expand(self) -> None:
        self.resize(900, 760) if self.width() < 700 else self.resize(456, 740)

    def _set_status(self, status: str) -> None:
        self.status_label.setText(status)
        normalized = status.lower()
        if "think" in normalized or "work" in normalized or "send" in normalized:
            self.mascot.set_state("thinking")
        elif "error" in normalized or "attention" in normalized:
            self.mascot.set_state("error")
        elif "offline" in normalized:
            self.mascot.set_state("offline")
        elif "ready" in normalized or "connect" in normalized:
            self.mascot.set_state("speaking")
        else:
            self.mascot.set_state("idle")

    def _topbar_mouse_press(self, event: Any) -> None:
        if event.button() == Qt.MouseButton.LeftButton:
            self._drag_offset = event.globalPosition().toPoint() - self.frameGeometry().topLeft()

    def _topbar_mouse_move(self, event: Any) -> None:
        if self._drag_offset is not None and event.buttons() & Qt.MouseButton.LeftButton:
            self.move(event.globalPosition().toPoint() - self._drag_offset)

    def closeEvent(self, event: Any) -> None:  # noqa: N802 - Qt override
        self.runtime.shutdown()
        event.accept()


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
        app = QApplication.instance() or QApplication(argv or sys.argv)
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
