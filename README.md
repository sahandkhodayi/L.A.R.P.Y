# L.A.R.P.Y. — Desktop AI Companion

L.A.R.P.Y. is a small desktop study companion. Chat is the main surface; Snapshot and study tools are built into the conversation flow:

- **Chat:** a persistent, streaming assistant for learning, problem-solving, planning and questions, with local conversation history.
- **Snapshot:** capture or import a textbook page, formula, screenshot or error; review locally extracted text/math; then ask the assistant about it.
- **Study tools:** quick actions for step-by-step explanations, study plans, notes, quizzes, flashcards and breaking goals into steps.

The current desktop UI is built with **native PySide6 / Qt Widgets**. It is not a website, browser app, WebView, Electron app, Tauri app or terminal-only interface. The default window is a compact floating study assistant that opens directly into chat, not a dashboard. The original Iced/Rust implementation remains in the repository as a separate prototype, but it is not needed to run or package the current app.

## Run it

### Windows users — portable app

Download the `LARPY-windows-x64` artifact from the latest successful **Windows portable desktop package** GitHub Actions run. Extract the ZIP and open `LARPY.exe`.

The portable app bundles its Python and Qt runtime. End users do **not** need to install Python, Rust, Cargo, WebView2, or a local LLM. On first launch, enter a TokenRouter API key. L.A.R.P.Y. stores it in the current user's `%USERPROFILE%\\.larpy\\.env` file. The Settings page can test the actual provider connection and replace the key.

This is currently a portable ZIP distribution, not a signed MSI or auto-updater. Windows builds are produced by GitHub Actions; the local packaging script is for maintainers.

### WSLg / Linux development

The app runs as a Linux desktop window through WSLg. From the repository:

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install --upgrade pip
python -m pip install -e .
python -m larpy
```

On first launch, paste your TokenRouter API key. For a terminal-only environment, run `python -m larpy --tui`.

On Windows and WSLg, the Chat Snapshot button hides the full Qt window and opens the **native Windows screen-clipping selector** through a PowerShell STA worker. A tiny L.A.R.P.Y. marker is shown in the bottom-right of the active monitor as a native Win32 window, not a WSLg/Wayland surface, so it cannot be recentered by the compositor. It does not activate or intercept clicks. Windows handles region selection; press **Esc** to cancel, and no custom full-screen overlay is drawn. When capture finishes or is cancelled, the marker closes and the full window returns at its saved size and position in the same restore call; there is no delayed position reset. Screenshot import then completes in the background. The window can be dragged from its title bar and resized with the bottom-right grip. The attachment offers **Read text** when OCR is installed, or **Install OCR (CPU)** when it is missing. That installer targets the exact Python interpreter running L.A.R.P.Y. and checks the actual Pix2Text/Transformers imports. Pix2Text inference runs in a separate, CPU-limited, killable process; use **Cancel read** to stop it. Only extracted text is included with your next chat message; the screenshot itself is not uploaded.

## API configuration

Default provider settings:

| Setting | Default |
| --- | --- |
| Provider | OpenAI-compatible TokenRouter |
| Base URL | `https://api.tokenrouter.com/v1` |
| Model | `deepseek/deepseek-v4.1-flash-1214-free` |
| Inference | Cloud API; no local LLM or GPU required |

The model route is treated as **text-only**. L.A.R.P.Y. does not upload screenshots to it or claim image understanding. The Snapshot flow is explicit: capture/import → local chat attachment → optional **Read text** action → review extracted Markdown/LaTeX → send a question. Only extracted text is sent to the text API.

Configure the app with:

- `LARPY_API_KEY` — API key (or enter it in the first-run dialog / Settings).
- `LARPY_PROVIDER` — currently `openai_compatible`.
- `LARPY_BASE_URL` — defaults to TokenRouter's OpenAI-compatible endpoint.
- `LARPY_MODEL` — defaults to `deepseek/deepseek-v4.1-flash-1214-free`.
- `LARPY_DB_PATH` — optional SQLite path; default is `~/.larpy/larpy.db`.
- `LARPY_REQUEST_TIMEOUT` — request timeout in seconds; default is `60`.

A root `.env` is supported for development. The first-run dialog saves the key to the per-user `~/.larpy/.env` configuration file and does not display it again. Keep both files out of source control.

## Snapshot and OCR

Snapshot supports local image import, preview, capture through the platform backend, an editable Markdown/LaTeX text area, local page saving and study actions: Explain, Math Tutor, Solve, Notes, Quiz and Ask.

The OCR engine is **Pix2Text**, CPU-only and optional. OCR is not run during capture: a screenshot appears in Chat immediately. When the OCR extra is missing, choose **Install OCR (CPU)** on the attachment to install CPU PyTorch first and Pix2Text second into the same environment that launched L.A.R.P.Y.; the install runs in a background worker. Then choose **Read text** to start local inference. On Linux/WSL, inference is isolated in a killable child process with a 210-second hard limit and a Cancel read control. **Do not install `.[ocr]` directly on Linux before installing CPU PyTorch.** Recent PyTorch Linux wheels on the default PyPI index can bundle CUDA 13 and NVIDIA libraries, which are unnecessary for this CPU OCR workflow.

From the activated project virtual environment, run:

```bash
bash scripts/install-ocr-cpu.sh
```

The script installs `torch` and `torchvision` from the official CPU-only PyTorch wheel index first, installs the OCR extra second, runs `pip check`, and verifies both the Pix2Text import and `transformers.utils.is_tf_available`. The OCR extra pins `transformers==4.57.6` and `huggingface-hub==0.36.2` because newer Transformers releases can break Pix2Text's imports. The script also verifies that `torch.version.cuda` is `None`. Pix2Text may still download its own recognition model weights the first time **Read text** is used; those are separate from CUDA runtimes.

Without the OCR extra, Snapshot capture/preview and manual text entry still work; the attachment offers **Install OCR (CPU)** instead of pretending local reading is available. The base Windows portable artifact currently packages the chat/Qt runtime but does not bundle Pix2Text's ML stack yet.

## Design direction

- Compact frameless desktop window that opens directly into chat.
- Black/charcoal surfaces with a restrained violet accent. No permanent mascot hero screen, dashboard or decorative animation; the robot appears only as a tiny, non-focus-stealing corner marker during Snapshot capture.
- Snapshot is a tool, not the home screen. Study actions live in a small Tools menu beside the chat composer.
- Streaming, cancellation, history and SQLite persistence are handled by the existing `DesktopRuntime` and `ConversationService`.
- No voice/microphone workflow in the current UI.

## Maintainer build

Python 3.11+ is required only on the machine that builds the app.

```bash
python -m pip install -e ".[desktop-build]"
```

On Windows PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\\package-windows.ps1
```

This creates `dist\\LARPY\\LARPY.exe` and `dist\\LARPY-windows-x64.zip`. GitHub Actions runs tests and uploads the portable Windows folder/ZIP as the `LARPY-windows-x64` artifact.

## Code map

- `src/larpy/ui/qt/app.py` — native Qt chat-first companion, Snapshot page, study tools, styling and first-run setup.
- `src/larpy/ui/desktop/controller.py` — background asyncio runtime, streaming events, chat/Reader operations.
- `src/larpy/conversation/` — provider-neutral conversation orchestration and persistence.
- `src/larpy/providers/` — OpenAI-compatible TokenRouter client and SSE streaming.
- `src/larpy/storage/` — local SQLite conversations and Reader records.
- `src/larpy/capture/` and `src/larpy/extraction/` — explicit capture/import and OCR formatting.
- `crates/` — retained Rust/Iced prototype; not required for the current desktop app.

## Tests

```bash
python -m pip install -e ".[dev,legacy-webview]"
pytest
ruff check src tests api scripts
ruff format --check src tests api scripts
mypy
```

Tests use mocked provider transports and do not require a live API key. The Settings connection test is an explicit live request to the configured provider.
