# L.A.R.P.Y. — Instructions for Coding Agents

L.A.R.P.Y. is a **native desktop AI companion**, not a website or a chatbot template. The current product UI is **PySide6 / Qt Widgets** and the current application backend is the retained Python service layer under `src/larpy/`. The Rust/Iced code under `crates/` is a preserved prototype; it is not required to run, test, or package the current app.

## Product direction

- **Small desktop companion.** Default to a compact floating window, never a full-screen dashboard or multi-card workbench. Open directly into chat; keep an expanded workspace available only when useful.
- **Chat plus useful study tools.** Chat is the main surface. Keep Snapshot one click away for screen capture or image import, local preview and explicit multimodal sending. Do not add OCR or screenshot text extraction. Put quick study actions (explain, plan, notes, quiz, flashcards, break a task into steps) in a compact Tools menu beside the composer.
- **Native UI only.** Use PySide6 Qt Widgets, QPainter and native platform APIs. No WebView, PyQtWebEngine, PySide6-WebEngine, Electron, Tauri, browser frontend, remote UI or hosted web app for the desktop product.
- **Visual identity.** Use a clean L.A.R.P.Y. wordmark and a black/charcoal palette with restrained violet accents. Do not add an orb, onion-like shape, animated mascot, robot head, emoji character, gradient blob, stock illustration or decorative hero graphic. Keep the UI compact, calm and tool-focused.
- **Qt surface hygiene.** Explicitly style `QAbstractScrollArea.viewport()` and child transcript widgets; never leave an empty chat surface to the native white system palette. Use a dark, useful empty state with a few relevant study starters, not an empty white panel or a large decorative welcome card. Keep the composer as the visual anchor; expose Snapshot and Tools beside it, and keep Settings in the title bar.
- **Voice is out of scope for now.** Do not add microphone capture, speech recognition or TTS until the user explicitly brings voice back.
- **Cloud inference only.** No local LLM, GPU requirement or model download for chat. Use the existing OpenAI-compatible provider adapter and keep the provider settings configurable.
- **Do not break the existing service layer.** Reuse `ConversationService`, `DesktopRuntime`, `ReaderService`, `SQLiteConversationStore`, capture modules and provider adapter. Do not rebuild a second networking or persistence stack in the UI.
- **No arbitrary local execution.** Never add model-generated shell execution or unapproved side effects.

## Default API route

- Provider: `openai_compatible`
- Base URL: `https://api.tokenrouter.com/v1`
- Model: `deepseek/deepseek-v4.1-flash-1214-free`
- Credential: `LARPY_API_KEY`; first-run setup and Settings store it in the current user's `~/.larpy/.env` file. Never log, print, commit, display or include the key in exceptions.
- Requests use `POST {base_url}/chat/completions` with SSE streaming. The default route is treated as **text-only**. Do not upload screenshots or claim vision support unless a separate vision-capable route has been explicitly configured and verified.
- Historical project verification of the user's TokenRouter key exists, but do not claim a current live connection is healthy unless the explicit Settings connection test succeeded in the current environment.

## Screenshot privacy and vision

- Capture is explicit and one-shot. Never capture continuously or in the background.
- During Windows/WSL capture, hide the main Qt window and retain only the small, non-activating L.A.R.P.Y. Core marker. Restore the saved geometry synchronously after success, cancellation, and failure.
- Preview the screenshot locally. Sending content to the provider is a separate, explicit action initiated by the user's Send button.
- Do not add OCR, Pix2Text, text extraction, local screenshot reading, or screenshot-to-text conversion to the chat workflow.
- Preserve the original image locally, then send it together with the user's message only when a separate vision-capable model is explicitly configured. The default text-only model must never receive image payloads.
- If image support is missing or rejected, retain the attachment and present a clear retryable error. Never silently omit the image.
- WSLg can display the app but cannot capture arbitrary Windows-host application windows. Use the existing Windows native capture helper for screenshot selection.

## Runtime and distribution

- **Development runtime:** Python 3.11+ with PySide6 Essentials (Qt Widgets; no WebEngine) and the project dependencies.
- **WSLg development launch:**
  ```bash
  python3 -m venv .venv
  source .venv/bin/activate
  python -m pip install -e .
  python -m larpy
  ```
- **Terminal fallback:** `python -m larpy --tui`.
- **Windows distribution:** PyInstaller one-folder package built by `scripts/package-windows.ps1` or the Windows GitHub Actions workflow. The portable ZIP bundles Python and Qt, so end users do not install Python, Rust, Cargo or WebView.
- Do not state that the current ZIP is a signed installer or has an automatic updater. Neither is implemented.
- Do not add screenshot-reading models or image-processing dependencies to the base Windows package. Vision inference uses the explicitly configured remote model route.

## Architecture

- `src/larpy/ui/qt/app.py`: native Qt widgets, chat-first layout, Snapshot and study tools, theme, first-run key dialog and UI-to-runtime actions.
- `src/larpy/ui/desktop/controller.py`: `DesktopRuntime`, background asyncio event-loop thread, streaming callbacks, Reader and history operations. Keep network I/O off the Qt GUI thread; use Qt worker threads for blocking wrappers.
- `src/larpy/conversation/`: orchestration, prompt building, local conversation state and streaming lifecycle.
- `src/larpy/providers/`: OpenAI-compatible/TokenRouter HTTP adapter, SSE parsing, response/error redaction and connection diagnostics.
- `src/larpy/storage/`: SQLite conversations, messages and Reader extractions.
- `src/larpy/reader.py` and `src/larpy/capture/`: explicit capture/import and local original-image storage. Legacy extraction modules are not part of screenshot-to-chat.
- `src/larpy/ui/app.py`: legacy Textual terminal interface, available only with `--tui`.
- `src/larpy/ui/desktop/`: legacy PyWebView shell/assets kept for regression/reference tests only. Do not extend or launch it as the product UI.
- `crates/`: historical Rust/Iced prototype. Do not require Cargo for the current app.
- `api/`, `index.html`, `render.yaml`: historical website/API experiments. Do not extend these for the desktop product.

## Working protocol

1. Inspect the branch, current working tree, existing patterns and related tests before edits. Preserve user changes.
2. Read this file, `.agent/PROJECT_CONTEXT.md`, the current ADRs and relevant modules before making architectural changes.
3. For non-trivial work, give a concise plan, then implement it. Do not stop at planning or leave the user with a prompt to run another agent.
4. Keep UI, provider, conversation orchestration, Reader and persistence separated. Prefer typed interfaces and narrow changes.
5. Tests must mock external APIs; no paid or live requests in automated tests, and tests must run without a display using `QT_QPA_PLATFORM=offscreen` if a Qt app is created.
6. Run `pytest`, `ruff check src tests api scripts`, `ruff format --check src tests api scripts` and `mypy` when available. Run Python compile checks before packaging.
7. Review changed files for race conditions, UI-thread blocking, secrets, screenshots sent without consent, unsupported image capabilities and user-data loss.
8. Report exact commands run, their real results, package/artifact location and limitations. Never claim tests or live API checks passed unless they were actually executed.

## Git and user data

- Never overwrite uncommitted user changes or push directly to `main` without explicit instruction.
- Work on a clearly named feature branch and preserve a backup branch before risky migrations.
- Never commit API keys, `.env` files, screenshots, OCR content, local SQLite databases, or personal conversation history.
- Do not delete the Rust prototype, legacy reference UI or existing user data as part of this UI migration.
