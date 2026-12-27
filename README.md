# L.A.R.P.Y. — Desktop AI Companion

L.A.R.P.Y. is a small desktop study companion. Chat is the main surface; Snapshot and study tools are built into the conversation flow:

- **Chat:** a persistent, streaming assistant for learning, problem-solving, planning and questions, with local conversation history.
- **Snapshot:** capture a screen region or import an image; type a question; send the original image and question together to an explicitly configured vision model.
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

On Windows and WSLg, the Chat Snapshot button hides the full Qt window and opens the **native Windows screen-clipping selector** through a PowerShell STA worker. A tiny L.A.R.P.Y. Core marker remains visible in the bottom-right of the active monitor as a native Win32 window. It does not activate or intercept clicks. Windows handles region selection; press **Esc** to cancel. No custom full-screen overlay is drawn. When capture finishes, is cancelled, or fails, the marker closes and the full window returns at its saved size and position. The screenshot is attached to the current chat. Type your question and press **Send**; L.A.R.P.Y. sends the original image and your text together in one multimodal request. The screenshot is never read or converted to text locally.

## API configuration

Default provider settings:

| Setting | Default |
| --- | --- |
| Provider | OpenAI-compatible TokenRouter |
| Base URL | `https://api.tokenrouter.com/v1` |
| Model | `deepseek/deepseek-v4.1-flash-1214-free` |
| Inference | Cloud API; no local LLM or GPU required |

The default model route is treated as **text-only** and never receives images. To use screenshots, configure a separate image-capable OpenAI-compatible model with `LARPY_VISION_PROVIDER` and `LARPY_VISION_MODEL`. Ordinary text-only messages continue using `LARPY_MODEL`. When you press Send with a screenshot attached, the original image bytes and your message are sent together to the configured vision model. No OCR or screenshot text extraction is performed. Without a configured vision model, the image stays on-device and L.A.R.P.Y. reports a clear error.

Configure the app with:

- `LARPY_API_KEY` — API key (or enter it in the first-run dialog / Settings).
- `LARPY_PROVIDER` — currently `openai_compatible`.
- `LARPY_BASE_URL` — defaults to TokenRouter's OpenAI-compatible endpoint.
- `LARPY_MODEL` — defaults to `deepseek/deepseek-v4.1-flash-1214-free` for text-only chat.
- `LARPY_VISION_PROVIDER` — set to `openai_compatible` to enable the separate image route.
- `LARPY_VISION_MODEL` — image-capable model ID at the configured endpoint. Set with `LARPY_VISION_PROVIDER`.
- `LARPY_DB_PATH` — optional SQLite path; default is `~/.larpy/larpy.db`.
- `LARPY_REQUEST_TIMEOUT` — request timeout in seconds; default is `60`.

A root `.env` is supported for development. The first-run dialog saves the key to the per-user `~/.larpy/.env` configuration file and does not display it again. Keep both files out of source control.

## Screenshot and image input

Screenshot capture is explicit and one-shot. L.A.R.P.Y. temporarily hides its main window while Windows Snipping Tool selects the region, leaving only the small non-activating L.A.R.P.Y. Core marker. The app restores its saved window geometry after success, cancellation, and failure. The captured image is previewed locally and remains attached to the current conversation until sent or discarded by starting another chat.

There is **no OCR, text extraction, or local screenshot reading** in this workflow. The original captured image is stored locally and sent only when the user presses Send with a message. The image and message are sent together to the configured vision model; previous image messages are retained as image context for later turns. Images remain associated with their conversation in local storage.

The ordinary chat model remains text-only by default. Configure a separate image-capable OpenAI-compatible model using `LARPY_VISION_PROVIDER=openai_compatible` and `LARPY_VISION_MODEL=<model-id>` to enable image understanding. The configured vision model shares `LARPY_BASE_URL` and `LARPY_API_KEY`. The project does not assume that a particular model ID supports images; verify the exact model with your provider. If no vision model is configured, or the provider rejects image input, the screenshot remains saved locally and the error is surfaced so the user can retry.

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
- `src/larpy/capture/` and `src/larpy/reader.py` — explicit capture/import, local original-image persistence and chat attachments. Legacy extraction modules are not used by the screenshot-to-chat flow.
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
