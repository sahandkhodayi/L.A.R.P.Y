# L.A.R.P.Y. Rust Architecture

## Workspace layout

```text
L.A.R.P.Y/
├── Cargo.toml                 # Rust workspace
├── crates/
│   ├── larpy-core/            # Domain models, config, state, conversation logic, traits
│   ├── larpy-provider/        # OpenAI-compatible + TokenRouter adapter, SSE, redaction
│   ├── larpy-storage/         # SQLite store + forward-only migrations
│   ├── larpy-reader/          # Local image import/preview, OCR boundary, formatter, math preview
│   ├── larpy-platform/        # Credentials, screen capture, external links, platform info
│   ├── larpy-voice/           # Separate recorder / STT / TTS adapters + voice service
│   ├── larpy-ui/              # Native Iced UI, theme, Canvas mascot, backend controller
│   └── larpy-app/             # `larpy` binary + `--doctor`, `--check-connection`, `--check-streaming`
├── assets/                    # Original mascot icon/artwork
├── docs/                      # ADR, architecture, preserved legacy Python README
├── packaging/                 # Windows Inno Setup script, Linux .desktop file
├── scripts/                   # Packaging/launch helper scripts
└── crates/*/tests/            # Rust unit/integration tests (mocked APIs, no display)
```

The legacy Python implementation remains in `src/larpy`, `api/`, `index.html`
and `tests/` temporarily; see "Migration state" below.

## Runtime data flow

```text
Iced UI (main thread)
  │  Command (tokio mpsc::UnboundedSender)          ▲ UiEvent (std::sync::mpsc)
  ▼                                                 │ polled on UI tick (33ms / 250ms reduced motion)
Backend worker thread (Tokio multi-thread runtime)
  ├─ ConversationService ── LarpyStore (SQLite, WAL) ── schema v4
  │       └─ ChatProvider: OpenAICompatibleProvider (reqwest + rustls) / TokenRouter defaults
  ├─ ReaderService ── Captures (private temp/saved dirs) + OcrEngine (Pix2Text Python worker)
  └─ VoiceService ── AudioRecorder + SpeechRecognizer + SpeechSynthesizer adapters
```

- The UI state never receives or stores the API key. It only holds transient
  password-field input while the user types a new key, clears it on submit, and
  the backend stores it in the OS credential store or environment.
- Streaming replies are emitted as deltas and coalesced by the UI tick. The
  user message is persisted before the provider call; the assistant message is
  persisted only after a complete, non-empty stream. Failed/cancelled partial
  replies stay visible marked `partial · not saved` and are never written.
- Cancellation uses `tokio_util::sync::CancellationToken`; the provider task
  aborts its HTTP response/body read on cancellation, and the core also selects
  on cancellation while awaiting the stream.

## Configuration and secrets

- `.env` in the current directory is loaded into an in-memory environment map
  without overriding existing process variables.
- `Settings` validation matches the Python app, including rejecting plain HTTP
  to remote hosts while allowing only explicit loopback forms (`localhost`,
  `127.0.0.0/8`, `::1`). IPv4-mapped IPv6 forms such as `::ffff:127.0.0.1`,
  `::ffff:7f00:1`, and `0:0:0:0:0:ffff:7f00:1` are **rejected** even where a
  runtime's `is_loopback` would classify them as loopback.
- API key precedence at startup: environment (`LARPY_API_KEY` / `.env`) first,
  then the OS credential store via the `keyring` crate. The keyring backend is
  Windows Credential Manager on Windows and the Linux kernel keyring
  (`linux-native` feature) on Linux; environment remains supported for
  development/headless environments.
- When saving a key from Settings: the key is validated, stored in the OS
  credential store, and used for the session. If the OS store is unavailable the
  key remains active for the session and the UI explicitly warns that it was
  not persisted. Keys are never logged, serialized or shown again.
- `SecretString` zeroizes its buffer on drop and prints `[REDACTED]` in Debug.
  Provider error details redact the API key and `Bearer ...` tokens, collapse
  whitespace and truncate to 300 characters.

## Provider (TokenRouter / OpenAI-compatible)

- Default base URL `https://api.tokenrouter.com/v1`; default model
  `deepseek/deepseek-v4.1-flash-1214-free`; both configurable.
- `reqwest` with `rustls-tls` (no OpenSSL system dependency), redirects disabled
  so the bearer key is never forwarded, per-request timeout and streaming idle
  timeout, bounded response bodies, incremental SSE parser with BOM/CRLF/
  multi-line data/comment handling and pre-data probe capture.
- Connection test performs a real tiny non-streaming completion and returns
  model/reply/latency; model discovery only lists `/models` and never marks the
  connection verified.
- Error categories: `auth` (401/403), `rate_limit` (429 + parsed `Retry-After`
  seconds or HTTP-date), `connection` (timeouts/network), `response` (malformed/
  empty/incomplete/error streams), `http` (other statuses), `config`.

## Storage and migration

SQLite schema (matches Python app through v3, adds v4 preferences):

| Version | Contents |
| --- | --- |
| v1 | `conversations`, `messages` + message index |
| v2 | `idx_conversations_updated` |
| v3 | `extractions` table + indexes, `messages.source_id/source_kind/source_label` |
| v4 | `preferences(key, value, updated_at)` |

Migrations are forward-only, transactional and preserve all existing rows.
The Rust store opens existing v1/v2/v3 databases without data loss, then adds
v4 preferences. Legacy `desktop.json` is imported once if no preferences exist;
the original file is left untouched. SQLite uses WAL mode, `synchronous=NORMAL`,
foreign keys, busy timeout 5000ms and owner-only permissions on POSIX where
possible. Tests cover v1 and v3 migrations with representative Reader/message
data, reopen persistence, CRUD/search escaping and preferences import.

## Reader and OCR

- Images are validated locally (PNG/JPEG/WEBP/BMP, max 25 MB, max 60M pixels)
  before being copied into the private captures `temp/` folder with SHA-256.
- Local previews are generated locally (thumbnail PNG bytes) and displayed by
  the native Iced image widget. Saving a page copies the image into `saved/`.
- OCR is an isolated optional boundary: `OcrEngine` trait with the existing
  Python Pix2Text CPU worker embedded as a script. The main application never
  requires Python for chat, storage, settings, capture/preview, manual editing
  or UI. If Pix2Text is unavailable, the Reader reports the exact reason/hint
  and still works without OCR.
- OCR blocks are formatted in Rust into Markdown/LaTeX with reading-order
  grouping, low-confidence and unknown-block warnings (ported from the Python
  formatter). Reader study modes (`Explain`, `Math Tutor`, `Solve`, `Notes`,
  `Quiz`, `Ask`) wrap extracted text as untrusted reference material in the
  core conversation service.
- Native math preview converts common LaTeX constructs into readable Unicode
  typography. This is a lightweight native formatter, **not** a full TeX/KaTeX
  layout engine; raw LaTeX remains editable and preserved for the model.
- Screen capture: Windows uses PowerShell/System.Drawing for primary-screen
  capture; Linux desktop uses available `grim`/`gnome-screenshot`/`scrot`/
  `maim`/`import`. On WSLg screen capture is honestly reported unavailable because WSL
  cannot reliably capture Windows-host applications; image import always works.

## Voice subsystem

- Separate traits: `AudioRecorder`, `SpeechRecognizer`, `SpeechSynthesizer`.
  Speech recognition and synthesis are distinct adapters and replaceable.
- TokenRouter's configured route is text-only. Only the recognized transcript is
  sent through the chat provider; audio is never uploaded.
- Default engines:
  - Microphone: Windows WASAPI via `cpal` (Windows target only); Linux/WSLg via
    `parecord`, `arecord`, or `ffmpeg -f pulse` when installed.
  - STT: optional local CPU `faster-whisper` worker via Python (embedded script);
    language mapping `en-US → en`, `fa-IR → fa`, `auto → None`.
  - TTS: Windows `System.Speech` via PowerShell; Linux `espeak-ng`/`espeak`/
    `spd-say` when installed.
- Push-to-talk is explicit (hold or toggle). Mic consent is required and
  disclosed in a modal before first use; revoked consent blocks recording.
  Stopping speech immediately kills the local TTS process. Transcripts stay
  visible in the conversation/composer. Unavailable engines report precise
  reasons and install hints.
- No always-listening or background recording exists.

## Native UI and mascot

- **Lark**, the lantern-archivist, is drawn natively with Iced Canvas geometry
  (`crates/larpy-ui/src/mascot.rs`) and mapped to application states:
  `IDLE` (breathing/blink), `LISTENING` (pulse rings + mic indicator),
  `THINKING` (orbit dot + visor scan), `SPEAKING` (animated voice bars),
  `WORKING` (progress dots), `ERROR` (X eyes + alert mark), `OFFLINE` (dimmed
  closed eyes + slash). Reduced motion freezes animations while keeping state
  poses distinct.
- Views: compact floating Companion (default ~420×640, resizable, remembered
  size/position, optional always-on-top, expanded ~920×700), Reader and
  Settings. The Companion has a compact header (mascot/live state, new chat,
  history overlay with search/rename/delete, Reader, Settings, expand,
  minimize, close), streaming message stream with stop/cancel/copy, quick
  actions (Ask, Capture & Read, Math Tutor, Explain, Summarize, Study/Quiz) and
  a multiline composer. Reader covers region capture/image import, saved pages,
  preview/zoom, local OCR progress, warnings, editable Markdown/LaTeX and
  rendered preview, study modes and explicit Send to model. Settings covers
  provider/API key entry, honest connection diagnostics, model discovery,
  themes (explicit Midnight default), reduced motion, always-on-top, hotkeys,
  voice/consent/language/rate, data paths and shortcuts. A pure-Rust file
  picker overlay is provided for image import, plus drag-and-drop.
- Screen capture: native Windows builds use a frozen virtual-desktop
  (`SM_XVIRTUALSCREEN`/per-monitor-v2 DPI aware) GDI capture with a topmost
  borderless selection overlay (drag rectangle, live dimensions, Esc/right-click
  cancels, display-change aborts) and crop the selected region to a private
  captures directory before opening it in Reader. Linux/Wayland uses
  `slurp`+`grim`; X11 uses `scrot`, `maim` or ImageMagick `import`. WSLg reports capture
  unavailable because it cannot capture Windows-host applications. Region
  capture runs on a blocking worker, never the UI thread; after a successful
  capture the crop opens in Reader and local OCR starts automatically when
  available.
- Window and hotkeys: the window persists size/position/always-on-top in local
  SQLite preferences. Native Windows registers global show/hide
  (`LARPY_HOTKEY`, default `Ctrl+Shift+Space`) and quick-capture
  (`Ctrl+Shift+S`) via `RegisterHotKey` on a dedicated message thread; failures
  surface warnings in Settings. Other platforms are inert there and use in-app
  shortcuts.
- Keyboard shortcuts: `Ctrl+N` new chat, `Ctrl+K` history/search, `Ctrl+1/2/3`
  views, `Ctrl+,` Settings, `Ctrl+E` expand/compact, `Ctrl+Shift+S` quick
  capture, `Ctrl+Shift+V` toggle push-to-talk while focused, `Esc` cancel/close,
  `Enter` send, `Shift+Enter` newline.
- Theme: explicit dark Midnight palette by default (`theme.rs` tokens), with
  optional Phosphor and Amber presets. On Wayland/WSLg, `sctk-adwaita` may log a
  one-shot `XDG Settings Portal` timeout for `color-scheme` while querying
  client-side decoration colors; it is independent of L.A.R.P.Y.'s theme and
  does not block startup.

## Tools and agent orchestration foundation

`larpy-core::tools` provides typed `ToolDefinition` argument schemas
(`validate_arguments`), an application allowlist (`PermissionPolicy`), explicit
per-call `ApprovalDecision` gating for sensitive tools, timeout/output caps,
cancellation, and name checks that reject shell/exec-style tools.
`AgentOrchestrator` bounds the number of tool calls per turn and records
bounded results. The default registry contains read-only `current_time` and
`search_conversations` tools. Provider-native tool-calling transport is not yet
wired into the streaming chat flow; the model never executes code or shell
commands directly.

## Migration state

The Rust application is the primary product. The existing Python code remains
in the repository as a working reference until Rust parity is proven and
continues to run its own test suite. Python is used at runtime only by optional
isolated OCR/STT workers; it is not required for ordinary chat, Reader
preview/edit/save, settings, storage or the native UI.

The hosted web deployment/client architecture (`index.html`, `api/`,
`render.yaml`, `requirements-api.txt`) and Python desktop shell are retired
from the product path and must not be extended. They remain temporarily as
reference artifacts for compatibility tests until parity is finalized; they
are not loaded or referenced by the Rust app.
