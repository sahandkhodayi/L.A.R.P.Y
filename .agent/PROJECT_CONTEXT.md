# Project Context

## Product direction (current)

L.A.R.P.Y. is a **small native desktop study companion** built with PySide6 / Qt Widgets. It is a compact floating black-and-violet assistant that opens directly into chat. Chat is the main surface; Snapshot and study actions are supporting tools. Keep it simple and useful, not a dashboard or elaborate workbench.

The active product runtime is the existing Python service layer in `src/larpy/`. The Rust/Iced implementation under `crates/` is preserved as a prototype but is **not the current app runtime** and must not be required for launch, development or packaging. The previous PyWebView HTML/JS UI under `src/larpy/ui/desktop/assets/` is legacy and must not be extended or launched.

The main UI is deliberately compact: a plain wordmark/status title bar (new chat, Settings, window controls), a message transcript, and one composer with Snapshot and a small Tools menu. Do not add a bottom tab bar, dashboard, permanent mascot hero screen, large hero card, or layered decoration. The sole mascot exception is the tiny, temporary non-focus-stealing robot marker shown in a screen corner while Snapshot is selecting a crop. Explicitly set the chat scroll viewport and transcript background so Qt's platform palette cannot create a white canvas. The empty state should offer a short question and a few practical study starters.

Voice is out of scope until the user explicitly asks for it again.

## Core workflows

1. **Study chat:** streaming assistant responses, cancellation, local history and a new-chat action. Chat is the default landing screen.
2. **Snapshot:** explicit screen capture or image import → local chat attachment. The user types a question and presses Send; the original image and the message are sent together as one multimodal turn. Do not run OCR or extract screenshot text.
3. **Study tools:** quick composer actions for step-by-step explanations, study plans, notes, quizzes, flashcards and breaking goals into steps. These actions must not pretend to have capabilities the provider/runtime does not implement.
4. **Local-first data:** SQLite conversations and messages plus original screenshot attachments stay on-device. An image leaves the device only when the user explicitly presses Send and a vision model is configured.

## Current API configuration

Default provider is TokenRouter through the OpenAI-compatible adapter:
- Model: `deepseek/deepseek-v4.1-flash-1214-free`
- Base URL: `https://api.tokenrouter.com/v1`
- Chat endpoint: `POST {base_url}/chat/completions`
- Models endpoint: `GET {base_url}/models`
- API key: `LARPY_API_KEY`; the native Qt first-run setup and Settings store it in `~/.larpy/.env`. Environment variables override the file. Never log or show the key.
- The default configured model route is text-only. An optional separate model ID, set with `LARPY_VISION_PROVIDER` and `LARPY_VISION_MODEL`, enables direct image input through the same OpenAI-compatible endpoint and API key. Verify support with the provider; never assume a model is vision-capable.

Historical project tests with the user's key previously confirmed the canonical TokenRouter endpoint and streaming behavior. Treat this as historical evidence only. A current connection is established only after an explicit real connection test through Settings.

## Architecture / source of truth

- `src/larpy/ui/qt/app.py`: native Qt Widgets, black/violet theme, compact Chat/Snapshot/Settings surfaces, study Tools menu, first-run API key flow.
- `src/larpy/ui/desktop/controller.py`: existing `DesktopRuntime`; it owns a background asyncio thread and emits typed-ish event dictionaries to the UI. Reuse its methods rather than building another networking/storage implementation.
- `src/larpy/conversation/service.py`: conversation lifecycle, streaming orchestration, persistence rules.
- `src/larpy/providers/openai_compatible.py`: TokenRouter/OpenAI-compatible HTTP and SSE streaming, diagnostics and error redaction.
- `src/larpy/storage/sqlite.py`: local SQLite persistence for conversations/messages/Reader pages.
- `src/larpy/reader.py` and `src/larpy/capture/`: capture/import and local original-image storage. Do not add screenshot OCR or text extraction to the chat flow.
- `src/larpy/ui/app.py`: legacy Textual terminal UI, launched only with `--tui`.
- `src/larpy/ui/desktop/`: legacy PyWebView shell and web assets, retained for reference/regression tests only.
- `crates/`: historical Rust/Iced prototype, not used by current desktop app.
- `api/`, `index.html`, `render.yaml`: old website/API experiments, not part of the current desktop architecture.

Keep network requests and blocking capture/import work off the Qt GUI thread. Use the existing `DesktopRuntime` and Qt worker threads. Keep SQLite operations on the runtime's owning loop/thread.

## Runtime and packaging

- Developer runtime: Python 3.11+ and `PySide6-Essentials` (Qt Widgets, no QtWebEngine).
- WSLg launch:
  ```bash
  python3 -m venv .venv
  source .venv/bin/activate
  python -m pip install -e .
  python -m larpy
  ```
- CLI fallback: `python -m larpy --tui`.
- Windows distribution: PyInstaller one-folder build via `scripts/package-windows.ps1` or the Windows GitHub Actions job. It bundles Python/Qt so end users need no Python, Rust, Cargo or WebView.
- Current output is portable ZIP/folder, not a signed MSI or self-updating installer.
- Screenshot understanding uses the original image with a separately configured vision model; it does not require Pix2Text, PyTorch, OCR packages, or model downloads. Do not install OCR extras or reintroduce a local screenshot-reading path.
- On native Windows and WSLg, Snapshot hides the full Qt window and invokes the native Windows screen-clipping selector through a PowerShell STA worker. That worker creates a tiny 60×60 Win32 L.A.R.P.Y. Core marker in the bottom-right of the monitor under the pointer, inside its working area, with `WS_EX_NOACTIVATE`, click-through styling and `SWP_NOACTIVATE`; do not create a WSLg Qt marker because Wayland may recenter it. Do not draw a custom full-screen overlay; let Windows display its own selector. Watch clipboard sequence changes and `ScreenClippingHost` lifetime so Esc is a quick, normal cancellation. Export a successful crop to a unique temporary PNG; use `wslpath` only for WSL. Close the marker and restore the main companion to its saved geometry synchronously on success, cancellation and failure. Do not apply a delayed geometry correction after restore: it can override a user's move. Use `QWindow.startSystemMove()` on title-bar press with a manual fallback, and keep the bottom-right `QSizeGrip` enabled for resize. The crop is attached to Chat after background import; the user types a question and presses Send to send the original screenshot with their message. Never OCR or extract screenshot text.

## Screenshot privacy defaults

- Capture is explicit and one-shot; never continuously capture.
- Preview the original screenshot locally before sending.
- Do not run Pix2Text, OCR, local reading, text extraction, or screenshot-to-text conversion.
- The default provider/model remains text-only and must never receive image payloads.
- When a separate vision model is configured, send the original screenshot and the user's message together only after an explicit Send action.
- If sending fails or is cancelled, keep the screenshot and prompt available for retry. Do not silently drop or duplicate the image.

## Tests and verification

- Python tests use mocked provider transport; automated tests must never call TokenRouter or require a paid API key.
- Qt tests should run headlessly with `QT_QPA_PLATFORM=offscreen`.
- Run `pytest`, `ruff check src tests api scripts`, `ruff format --check src tests api scripts`, `mypy`, and `python -m compileall -q src scripts` when available.
- Live TokenRouter connectivity must be checked only by an explicit Settings test or a user-approved live smoke test; do not claim a current test passed without executing it.
