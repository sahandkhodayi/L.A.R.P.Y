# L.A.R.P.Y. Desktop Architecture

## Current application

The active desktop app is a native **PySide6 / Qt Widgets** application. The Rust/Iced workspace remains in the repository as a historical prototype, but is not part of the current desktop launch or Windows packaging path.

```text
Qt Widgets UI (main / GUI thread)
  ├─ Chat: default landing page, history, Markdown, streaming and cancellation
  ├─ Snapshot: capture/import, image preview, OCR/LaTeX editor, study actions
  ├─ Study tools: composer menu for explanations, plans, notes, quizzes and flashcards
  └─ Settings: API key, model connection diagnostics, privacy information
        │
        ├── Qt worker pool ── blocking facade calls / file pickers / OCR
        │
        ▼
DesktopRuntime (src/larpy/ui/desktop/controller.py)
  └─ dedicated asyncio event-loop thread
       ├─ ConversationService
       │    └─ OpenAICompatibleProvider (httpx + TokenRouter SSE)
       ├─ ReaderService
       │    ├─ CaptureManager
       │    └─ OcrService (optional Pix2Text CPU engine)
       └─ SQLiteConversationStore
```

The Qt UI never calls the TokenRouter endpoint itself. It calls the existing `DesktopRuntime` facade. The runtime keeps the provider client and synchronous SQLite connection on its own event-loop thread, while emitting stream events back to the Qt main thread. Blocking wrapper methods and capture/import work run from Qt workers. On Linux/WSL, Pix2Text runs in a separate CPU-limited child process rather than an asyncio executor thread, so it can be killed without leaving native inference threads behind.

## Native UI

- Qt Widgets only: no embedded browser, WebView, HTML/CSS/JavaScript frontend, Electron or Tauri.
- Compact floating default window (approximately 420×640) with an expand toggle, native title-bar move (manual fallback), bottom-right resize grip, minimize and close controls.
- Open directly into Chat. Snapshot is a supporting tool; the chat composer exposes a small Study Tools menu.
- Palette: near-black surfaces with restrained violet accents. Use the L.A.R.P.Y. wordmark in the main window; a tiny robot icon is allowed only as a temporary, non-focus-stealing corner marker during Snapshot capture. No dashboard or decorative hero illustration.
- UI states include starting/ready/thinking/stopped/API error and Snapshot status. Do not invent completion while a background request is pending.
- The title bar contains new chat, Settings and window controls; Snapshot and Tools are attached to the composer. There is no bottom tab bar or dashboard.
- The transcript scroll viewport and its child widget must receive explicit dark styling. The empty state uses concise study starters so the default chat surface never appears as a blank system-colored rectangle.
- Voice has intentionally been removed from the current UI.

## Chat and provider

The conversation UI uses `DesktopRuntime.start_turn`, `cancel_turn` and backend stream events. The Python `ConversationService` owns the lifecycle: the user message is persisted before provider access; the assistant message is stored only after a complete, non-empty stream. Failed or cancelled partial replies stay visible but are not persisted as complete assistant messages.

Provider defaults:

- Base URL: `https://api.tokenrouter.com/v1`
- Model: `deepseek/deepseek-v4.1-flash-1214-free`
- Endpoint: `POST {base_url}/chat/completions`
- Streaming: OpenAI-compatible SSE
- Secret: `LARPY_API_KEY`; never put it in logs, the UI model state or serialized runtime metadata.

The default route is text-only. Reader screenshots are not uploaded. The UI shows a real connection-test result via `DesktopRuntime.test_connection`; model configuration or a successful HTTP models list alone is not proof that chat completion works.

## Reader and privacy

Snapshot / Reader flow:

1. User explicitly captures a screen region or imports an image.
2. The crop is stored locally and shown as an attachment in Chat; capture never starts OCR automatically.
3. The user chooses **Read text** to start local Pix2Text OCR when the optional `ocr` extra is present.
4. On Linux/WSL, Pix2Text runs in a separate process with CPU thread limits and a 210-second hard timeout. **Cancel read** kills that process; closing the UI waits for Qt workers to finish before destroying their signal objects.
5. OCR output and LaTeX are editable. Only reviewed/extracted text can be included in a subsequent chat message.

The `ReaderService` and storage schema are reused; image bytes are not sent by the default route. OCR is optional because the Pix2Text/PyTorch stack is much larger than the normal app. The base Windows portable artifact currently does not bundle these ML dependencies. The interface must tell users that OCR is unavailable rather than pretend it ran.

On native Windows and WSLg, the Qt Snapshot action saves the main-window geometry and hides the full Qt window. The PowerShell STA worker creates a tiny 60×60 native Win32 L.A.R.P.Y. marker at the bottom-right of the monitor containing the pointer, inside that monitor's working area. It uses `WS_EX_NOACTIVATE`, click-through styling and `SWP_NOACTIVATE`; it is not a WSLg/Wayland surface, so the compositor cannot recenter it or steal desktop input. The app then invokes the native Windows screen-clipping selector from that same worker; it does not create a custom full-screen overlay. The worker watches the Windows clipboard sequence and `ScreenClippingHost` lifetime, exports a successful crop to a unique temporary PNG, and uses `wslpath` only under WSL. Pressing **Esc** is a normal cancellation. On success, cancellation or failure, the marker is closed and the full companion is restored to its saved geometry synchronously before control returns to the user. No delayed position correction runs after restore, so it cannot snap the window back during a drag. The title bar uses Qt's native `startSystemMove()` with a manual fallback; the bottom-right `QSizeGrip` resizes the frameless window. Image import runs in the background. Captured crops appear as local image attachments in Chat. OCR is optional and user-triggered with **Read text**. The OCR extra pins `transformers==4.57.6` and `huggingface-hub==0.36.2` to the known-compatible Pix2Text stack; the CPU installer runs `pip check` and explicitly imports Pix2Text and `transformers.utils.is_tf_available` before reporting success. On Linux/WSL the model runs in a killable CPU-limited child process; **Cancel read** terminates it, and UI close waits for workers to finish. Only extracted text can be sent to the text-only provider.

## Configuration and storage

- Default database: `~/.larpy/larpy.db`.
- First-run setup accepts a TokenRouter API key and writes `~/.larpy/.env`; environment variables override files. The key is not stored in SQLite/preferences or logged.
- Local captures are stored under the database app-data directory.
- Root `.env` remains useful for development and is ignored by git.
- Existing Python database schema/migrations remain the persistence source of truth.

## Runtime and distribution

Developer launch from WSLg/Linux:

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -e .
python -m larpy
```

Terminal-only fallback: `python -m larpy --tui`.

Windows packaging uses PyInstaller one-folder mode via `scripts/package-windows.ps1`. The output is a portable directory and ZIP containing the Python runtime, PySide6 and application code. End users do not need Python, Rust, Cargo or WebView. The package is not currently signed and does not have an auto-updater. The separate Pix2Text/PyTorch OCR stack is not in the base bundle.

## Repository layout

- `src/larpy/ui/qt/` — current native Qt desktop UI.
- `src/larpy/ui/desktop/controller.py` — reused backend runtime facade.
- `src/larpy/conversation/`, `providers/`, `storage/`, `reader.py`, `capture/`, `extraction/` — current backend and Reader.
- `src/larpy/ui/app.py` — legacy terminal UI.
- `src/larpy/ui/desktop/assets/` — preserved legacy PyWebView assets; not used by current desktop.
- `crates/` — archived Rust/Iced prototype.
- `api/`, `index.html`, `render.yaml` — legacy hosted-web experiment; not the desktop app.
