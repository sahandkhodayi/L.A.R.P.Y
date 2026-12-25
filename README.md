# L.A.R.P.Y. — Native Rust Desktop AI Companion

L.A.R.P.Y. is a real native desktop personal AI assistant written in **Rust**
with **Iced** (CPU software renderer, no WebView/HTML/CSS/JS, no GPU required).
It talks to cloud models through an OpenAI-compatible API (default:
TokenRouter `https://api.tokenrouter.com/v1`, model
`deepseek/deepseek-v4.1-flash-1214-free`), stores conversations/Reader pages
locally in SQLite, includes an original animated native mascot, a native Reader
workflow, and a separate push-to-talk voice subsystem.

**No Tauri, Electron, pywebview, browser frontend, localhost web UI or hosted
website is used by the primary application.**

## Quick start

### Requirements

- Rust 1.80+ (built/tested with Rust 1.98) and Cargo
- A TokenRouter / OpenAI-compatible API key (`LARPY_API_KEY`, `.env`, or saved
  in OS credentials from Settings)
- Windows 10/11 or Linux/WSLg with a graphical display
- No GPU and no local model required

### Windows (PowerShell)

```powershell
cargo build --release -p larpy-app
.\target\release\larpy.exe
```

Or with an API key in the environment / `.env` in the working directory:

```powershell
$env:LARPY_API_KEY = "your-tokenrouter-api-key"
.\target\release\larpy.exe
```

You can also add/change the API key in **Settings → Provider & connection**;
it is stored in Windows Credential Manager and never shown again. See
[Packaging](#windows-packaging) for building an installer.

### WSLg / Linux

```bash
cargo run --release -p larpy-app --bin larpy
```

WSLg provides the native window (`DISPLAY`/`WAYLAND_DISPLAY`). If you force the
X11 backend on a minimal Ubuntu image, install `libxkbcommon-x11-0`; the default
Wayland path in WSLg works without extra system packages for the software
renderer. The app never silently falls back to a terminal UI if no desktop is
available; it prints a clear error and exits.

Headless diagnostics and live provider checks (no window):

```bash
cargo run --release -p larpy-app --bin larpy -- --doctor
larpy --check-connection   # tiny real completion; verifies key/route/model
larpy --check-streaming    # one real streaming SSE completion
```

`--doctor` prints storage schema/migration counts, credential source,
OCR/voice engine availability and platform/WSLg notes without printing keys.
`--check-connection` and `--check-streaming` require a configured key and make
a real request; automated tests never call paid/real endpoints.

## Configuration

`.env` in the current directory is loaded without overriding existing
environment variables. Existing variables take precedence. API keys are never
committed, logged, shown again in the UI, or written to SQLite/preferences.

| Variable | Default | Purpose |
| --- | --- | --- |
| `LARPY_API_KEY` | — | Bearer key. Stored in env/`.env`, or OS credentials from Settings. |
| `LARPY_PROVIDER` | `openai_compatible` | Provider adapter. |
| `LARPY_BASE_URL` | `https://api.tokenrouter.com/v1` | OpenAI-compatible base URL. Remote hosts require `https://`; plain `http://` only for loopback (`localhost`, `127.0.0.0/8`, `::1`). IPv4-mapped IPv6 loopback forms are rejected. |
| `LARPY_MODEL` | `deepseek/deepseek-v4.1-flash-1214-free` | Model id. The default TokenRouter route is text-only. |
| `LARPY_DB_PATH` | `~/.larpy/larpy.db` | SQLite database (auto-migrates existing Python schema v1–v3 to v4 without data loss). |
| `LARPY_REQUEST_TIMEOUT` | `60` | Request/idle timeout seconds (0 < t ≤ 600). |
| `LARPY_SYSTEM_PROMPT` | built-in | Override system prompt (empty disables it). |
| `LARPY_HOTKEY` | `Ctrl+Shift+Space` | In-app push-to-talk toggle shortcut documentation/config (global OS hook not yet in Rust build). |
| `LARPY_PYTHON` | `python3`/`python` | Interpreter for optional Pix2Text OCR and faster-whisper workers. |
| `LARPY_OCR_TIMEOUT` | `180` | Optional OCR worker timeout seconds. |
| `LARPY_WHISPER_MODEL` | `base` | Local CPU faster-whisper model name. |
| `LARPY_STT_TIMEOUT` | `300` | Optional STT worker timeout seconds. |
| `LARPY_LOG` | `warn` | Tracing filter for stderr diagnostics. |

Provider settings edited in the desktop app are persisted as local preferences
when the corresponding environment variables are not explicitly set.

API key storage precedence at startup: environment/`.env` first, then OS
credential store (Windows Credential Manager on Windows; Linux kernel keyring
via the `keyring` crate's `linux-native` backend on Linux). If the OS store is
unavailable when saving a key, the UI clearly warns that the key is active for
this session only. Headless/development environments can always use
`LARPY_API_KEY`.

## Native desktop experience

- **Home / command center:** mascot with live assistant state, focused command
  bar, quick actions, recent conversations, provider/system status, Reader and
  voice availability cards.
- **Chat workspace:** persistent conversations stored in SQLite, sidebar
  conversation search (title + message contents), new/switch/rename/delete with
  confirmation, streaming replies with Stop (`Esc`), copy actions, native
  Markdown rendering with code blocks and LaTeX-to-Unicode math, partial replies
  kept visible as `partial · not saved` and never persisted.
- **Reader workspace:** import image (in-app native file picker or drag-and-drop
  image onto window), local preview, optional local CPU OCR via the isolated
  Python Pix2Text worker, warnings, editable Markdown/LaTeX, native rendered
  preview, save/delete pages locally, study modes **Explain / Math Tutor /
  Solve / Notes / Quiz / Ask**, and explicit **Send to model** (text only).
- **Settings:** provider base URL/model, API key input (write-only), real
  **Test connection** (tiny completion; only this shows Verified), **Discover
  models** (never claims verified connectivity), honest error categories with
  `Retry-After`, themes Midnight/Phosphor/Amber, reduced motion, voice consent
  & engines, TTS rate/voice/language, local data paths and shortcuts.
- **Accessibility & motion:** high-contrast dark themes, keyboard shortcuts,
  visible focus/borders, descriptive labels, reduced-motion mode that freezes
  mascot animation while preserving distinct state poses. Screen-reader
  semantics are limited by Iced 0.13 (see ADR-001).
- **Responsive** layout: sidebar collapses below 940 px to a compact top bar;
  Reader/Chat/Home panels adapt for narrow windows (min 680×540).

### Original character: Lark, the lantern-archivist

The companion is an original vector character drawn natively with Iced Canvas
(no image/JS/WebView): a hooded desk companion with a diamond crest, visor eyes,
fin-wings and a responsive core. States:

| State | Visual behavior |
| --- | --- |
| `IDLE` | Subtle breathing + occasional blink, slow orbit dot |
| `LISTENING` | Pulse rings, raised fins, visible microphone indicator |
| `THINKING` | Orbit progression + visor scan line |
| `SPEAKING` | Animated voice bars in the core |
| `WORKING` | Rotating progress dots |
| `ERROR` | Red X eyes + alert mark |
| `OFFLINE` | Dimmed closed eyes + disconnected slash |

States are driven by real application events (streaming, capture/OCR/reading,
speaking, failures/offline), not decorative toggles. Artwork/icon files live in
`assets/` (`icon.png`, `icon.ico`, `mascot.svg`).

## Voice interaction

Voice is a separate replaceable subsystem (`crates/larpy-voice`). The
TokenRouter configured route is **text-only**: raw audio is never sent to it.

- Explicit push-to-talk only: hold the top-bar PTT button, click it quickly to
  toggle, or use `Ctrl+Shift+Space` while the window is focused. No always-on
  microphone or background recording.
- First use requires explicit microphone consent via a disclosure modal; consent
  is stored in preferences and can be revoked in Settings.
- **Recognition** (separate adapter): optional local CPU `faster-whisper`
  worker (`pip install -e ".[voice]"`); audio is transcribed locally and not
  stored. English (`en-US → en`) and Persian (`fa-IR → fa`) are passed through
  where the engine supports them.
- Recognized transcript is shown in the conversation/composer and can auto-send
  through the normal provider interface (toggle in Settings) or stay in the
  composer for review.
- **Synthesis** (separate adapter): Windows `System.Speech` via PowerShell;
  Linux `espeak-ng`/`espeak`/`spd-say` when installed. Auto-speak is optional;
  **Stop speaking** / `Esc` stops immediately by terminating the local process.
- **Microphone capture:** Windows WASAPI via `cpal` (target-specific);
  Linux/WSLg via `parecord`, `arecord`, or `ffmpeg -f pulse` when installed.
  If an engine/tool is missing the UI shows the exact reason and install hint
  instead of faking availability.

In this development WSLg environment no microphone/STT/TTS engines are
installed except `ffmpeg`; therefore real speech IO was not executed here and
the UI reports recognition/synthesis unavailable. The state machine, consent,
PTT flow, language mapping, stop-speaking and error behavior are tested with
mock adapters. Windows voice paths compile only on Windows and remain to be
validated on a native Windows machine.

## Reader, OCR and math

- Image import/preview/save are fully native Rust (`image` crate + Iced).
- OCR remains an optional isolated Python **Pix2Text** worker behind the
  `OcrEngine` trait (`pip install -e ".[ocr]"`). This is not a claim that OCR
  was rewritten in Rust; the main app never requires Python for chat, storage,
  settings, UI or Reader preview/editing/saving.
- Local CPU OCR preserves text + LaTeX, reading order, block confidence and
  low-confidence/unknown-block warnings. Images are never uploaded.
- **Math rendering:** native preview converts common LaTeX (fractions, roots,
  superscripts/subscripts, Greek letters, operators, `\text`, `\sum` limits…)
  to readable Unicode typography. Raw LaTeX stays editable and is sent to the
  model. This is not a full TeX/KaTeX layout engine (documented limitation).
- WSLg cannot capture Windows-host windows; screen capture is disabled/reported
  unavailable there. On Windows primary-screen capture uses native
  PowerShell/System.Drawing; on Linux desktops available capture tools are
  used. Image import always works. Region capture is not implemented in the
  Rust build.

## Windows packaging

```powershell
# Build release executable
cargo build --release -p larpy-app

# Optional: stage distribution folder / installer (requires Inno Setup ISCC for installer)
powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
```

`packaging\larpy.iss` is an Inno Setup script for a per-user installer,
Start-menu shortcut and app icon (`assets\icon.ico`). The window icon is also
embedded at runtime from `assets\icon.png`. The packaged app is a normal native
Windows executable; no WebView2 or browser runtime is required.

## Linux / WSLg launch

```bash
cargo run --release -p larpy-app --bin larpy
# optional desktop entry / local install:
./scripts/install-linux.sh
```

WSLg notes and limitations:

- WSLg displays Linux GUI windows on the Windows desktop; WSLg cannot capture
  arbitrary Windows-host application windows, so screen capture is marked
  unavailable there. Import an image or run L.A.R.P.Y. natively on Windows.
- Global OS hotkey registration is not yet wired in the Rust build; in-app
  shortcuts work while focused (`Ctrl+Shift+Space` toggles push-to-talk).
- No GPU is required; tiny-skia renders on CPU via software. If forcing X11
  instead of Wayland on minimal images, `libxkbcommon-x11-0` may be needed.

## Architecture and decision records

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — crates, data flow, storage
  migrations, provider behavior, Reader/OCR/voice, security/privacy.
- [`docs/ADR-001-native-ui.md`](docs/ADR-001-native-ui.md) — Slint vs Iced
  evaluation, spike evidence (Slint/Fontconfig build failure; Iced software
  renderer working in WSLg), trade-offs and accessibility/licensing notes.
- [`docs/LEGACY_PYTHON_README.md`](docs/LEGACY_PYTHON_README.md) — preserved
  legacy Python/Web/TUI documentation and existing uncommitted workspace notes.

Crate layout:

```text
crates/
  larpy-core/      models, validated config, state machine, conversation service, traits
  larpy-provider/  OpenAI-compatible/TokenRouter client, SSE parser, cancellation, redaction
  larpy-storage/   SQLite store, migrations v1→v4, preferences/legacy desktop.json import
  larpy-reader/    image validation/import/preview, OCR trait + Pix2Text worker, formatter, math
  larpy-platform/  keyring/env secrets, screen capture, external links, WSL/WSLg detection
  larpy-voice/     recorder/STT/TTS adapters, consent-gated push-to-talk service
  larpy-ui/        Iced views, theme tokens, Canvas mascot, Markdown renderer, backend bridge
  larpy-app/       `larpy` binary (`--doctor`, `--check-connection`, `--check-streaming`)
```

## Tests and checks

Rust (no real API keys/payments; mock local HTTP servers for provider tests):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --workspace
```

The legacy Python suite remains preserved and passing (including the
IPv4-mapped IPv6 loopback regression test):

```bash
pytest
ruff check src tests api
ruff format --check src tests api
mypy
```

GitHub Actions runs both the Rust job and the existing Python 3.11/3.12 + Node
frontend checks. CI uses mocked HTTP transports and requires no API key.

## Migration state and limitations

- **Rust is primary.** Chat, streaming, cancellation, conversation history,
  SQLite migrations, preferences, secure credentials, Reader preview/edit/save,
  OCR boundary, voice state/adapter layer and the native desktop UI are in Rust.
- **Temporarily Python-based (optional workers only):** Pix2Text OCR and
  faster-whisper speech-to-text remain optional local Python workers behind
  stable Rust traits; the app runs without Python for all other features.
- **Tools/agent foundation:** `larpy-core::tools` and `AgentOrchestrator`
  provide typed tool schemas, allowlists, per-call approval gates for sensitive
  tools, shell/exec-name prohibition, timeouts, output caps and cancellation.
  Only read-only local tools are registered now; provider-native tool-calling
  transport is not wired into chat yet (follow-up work).
- **Legacy web/Python files:** the hosted web deployment/client architecture
  (`index.html`, `api/`, `render.yaml`, `requirements-api.txt`) and the Python
  desktop shell are retired from the product path and must not be extended.
  They are retained temporarily as reference artifacts for the existing Python
  tests and because they contain uncommitted workspace changes; the Rust app
  never loads them. The Python `--tui` remains available in the legacy package.
- **Known limitations:**
  - Iced 0.13 screen-reader/accessibility semantics are limited (keyboard,
    contrast, focus and reduced-motion are provided).
  - Native math preview is a lightweight LaTeX-to-Unicode formatter, not full
    TeX/KaTeX layout.
  - Screen capture is not yet wired to return a live capture of Windows-host
    windows from WSLg; WSLg reports it unavailable honestly. Region selection is
    not implemented in Rust.
  - Global OS hotkey/tray/background startup are not yet implemented in Rust;
    closing the window exits the app.
  - Real microphone/STT/TTS engines were not available in this WSLg environment
    (tests use mocks; UI reports unavailable); Windows-specific voice capture/
    System.Speech paths and native Windows execution must be validated on a
    Windows machine (this environment is Linux/WSLg).
  - Provider calls have no automatic retry/backoff; rate limits show
    `Retry-After` and manual retry. Partial replies are never persisted.
  - Model switches in Settings are stored as local preferences; `/model`-style
    session commands belong to the legacy TUI.
  - Live verification in this environment is reported in the final delivery
    notes; run `larpy --check-connection` / `--check-streaming` to verify your
    own route (key is never printed).
