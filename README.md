# L.A.R.P.Y.

A local, terminal-based personal AI system assistant powered by cloud LLM APIs.

This repository contains the **Sprint 1 foundation** (a terminal chat
interface, `larpy --tui`) plus the **Milestone 1 desktop application**
(`larpy`): a compact floating window built with pywebview/WebView2 that streams
responses from an OpenAI-compatible provider (default: TokenRouter) and persists
conversations in local SQLite. It is text-only, has no tools, and never executes
model-generated code or commands. Screen capture is a placeholder for a future
milestone.

## Requirements

- Python 3.11 or newer
- A terminal (Windows Terminal / PowerShell on Windows, or any Linux/WSL shell)
- On Windows: Microsoft Edge WebView2 Runtime (preinstalled on Windows 10/11) for the desktop window
- An API key for an OpenAI-compatible chat-completions endpoint
- No GPU or local model is required

## Install

### Windows (PowerShell)

```powershell
py -3.11 -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install -e ".[dev]"
```

### WSL / Linux

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -e ".[dev]"
```

Omit `[dev]` if you only want to run the app.

## Configure

Copy `.env.example` to `.env` in the directory where you start L.A.R.P.Y. and
fill in your key. Existing environment variables take precedence over `.env`.
Never commit `.env`.

Alternatively, set environment variables directly:

```powershell
# PowerShell
$env:LARPY_API_KEY = "your-tokenrouter-api-key"
larpy
```

```bash
# WSL / Linux
export LARPY_API_KEY="your-tokenrouter-api-key"
larpy
```

| Variable | Required | Default | Purpose |
| --- | --- | --- | --- |
| `LARPY_API_KEY` | Yes | — | API key sent as `Authorization: Bearer ...`. Never logged or displayed. |
| `LARPY_PROVIDER` | No | `openai_compatible` | Provider adapter. Currently only `openai_compatible` is implemented. |
| `LARPY_BASE_URL` | No | `https://api.tokenrouter.com/v1` | Base URL of an OpenAI-compatible API (`POST {base_url}/chat/completions`). Remote endpoints must use `https://`; plain `http://` is allowed only for loopback hosts (`localhost`, `127.0.0.0/8`, `::1`). |
| `LARPY_MODEL` | No | `deepseek/deepseek-v4.1-flash-1214-free` | Model identifier. The configured TokenRouter free route is text-only. |
| `LARPY_DB_PATH` | No | `~/.larpy/larpy.db` | SQLite database location. |
| `LARPY_REQUEST_TIMEOUT` | No | `60` | Request timeout in seconds (greater than 0, at most 600). |
| `LARPY_SYSTEM_PROMPT` | No | built-in prompt | Override the system prompt. Set it to an empty value to disable it. |
| `LARPY_HOTKEY` | No | `Ctrl+Shift+Space` | Global show/hide shortcut for the Windows desktop window. |

## Run

```bash
larpy            # desktop window (Windows); use --tui on WSL/Linux without a webview backend
larpy --tui      # terminal interface (Textual)
```

### Desktop interface

`larpy` launches a compact ~700×520 resizable dark terminal-inspired window on
Windows using the native pywebview/WebView2 shell:

- Conversation sidebar with new chat, switch, rename, and delete.
- Markdown rendering with locally bundled syntax highlighting and KaTeX math
  rendering (no CDN or network assets).
- Streaming responses with immediate thinking indicator and Stop button.
- Multiline composer: `Enter` sends, `Shift+Enter` inserts a newline, `Esc`
  cancels generation while streaming.
- Model selector (session-only), Think toggle (disabled unless the active
  provider/model advertises reasoning support), settings panel with themes,
  always-on-top toggle, local storage info, and privacy note.
- Global show/hide hotkey (`LARPY_HOTKEY`, default `Ctrl+Shift+Space`), native
  window controls (minimize, maximize, close, resize), and remembered window
  geometry/theme in `desktop.json` alongside the database (default
  `~/.larpy/desktop.json`).
- The screenshot button is a placeholder for future local OCR integration;
  attachments are also a placeholder.

On WSL/Linux, the desktop shell requires a supported pywebview GUI backend
(GTK WebKit / Qt) and native Windows features (WebView2, global hotkey) are not
available; use `larpy --tui` there.

### Terminal interface (`--tui`)

On startup L.A.R.P.Y. resumes the most recently updated conversation. The
previous conversation stays saved when you start a new one.

### Commands

| Command | Behavior |
| --- | --- |
| `/help` | Show available commands. |
| `/new` | Start a new conversation; the current one stays in history. |
| `/clear` | Permanently delete the current conversation from SQLite and clear the screen. |
| `/history` | List recent conversations (up to 20) with id, local time, message count, and title. |
| `/history <id>` | Load a saved conversation and continue it. |
| `/model` | Show the provider, active model, and capabilities (streaming / text-only). |
| `/model <model-id>` | Switch the model for the current session (not persisted). |
| `/exit` | Quit (alias: `/quit`). |

Press `Esc` while a reply is streaming to cancel it. Streaming is not saved as
an assistant message if it is cancelled or fails partway; the partial text
stays visible with a notice, and the user message remains in history.

## Architecture

```text
src/larpy/
  cli.py                 Entry point, --tui flag, .env loading, resource lifecycle
  config.py              Environment parsing, validation, .env loader
  errors.py              User-facing error hierarchy (no secrets in messages)
  models.py              Provider-neutral messages, conversations, stream events
  providers/
    base.py              ChatProvider protocol + capability metadata
    openai_compatible.py httpx client, SSE parsing, HTTP/network error mapping
  conversation/
    service.py           Active conversation, context assembly, streaming turn logic
  storage/
    base.py              ConversationStore protocol
    sqlite.py            SQLite schema v2, forward migrations, CRUD, WAL mode
  ui/
    app.py               Textual app, widgets, commands, streaming worker (--tui)
    commands.py          Slash-command parser (pure)
    text.py              Terminal text sanitization
    viewmodels.py        JSON-serializable DTOs for the desktop UI
    desktop/
      shell.py           pywebview window, hotkey, geometry, dark titlebar
      bridge.py          JS API bridge, event push, preferences, window actions
      controller.py      Thread-safe backend runtime over ConversationService
      hotkey.py          Windows RegisterHotKey wrapper
      settings_store.py  Local desktop preferences (JSON, no secrets)
      assets/            Local HTML/CSS/JS + vendored markdown-it, highlight.js, KaTeX
```

Key design decisions:

- **Provider adapter boundary.** `ConversationService` only sees
  `ChatProvider` events (`TextDelta`, `StreamComplete`) and `ProviderError`
  subclasses. Gateway-specific SSE parsing, error status mapping, and
  `Retry-After` handling live in `OpenAICompatibleProvider`. `ProviderCapabilities`
  explicitly records `supports_vision=False`; a vision-capable provider can be
  added later without touching conversation logic. The UI never sends images.
- **Direct `httpx` instead of an SDK.** Streaming SSE parsing is small and
  explicit, dependency weight stays low, and error mapping/redaction is under
  our control. Remote base URLs must use HTTPS; plain HTTP is accepted only for
  loopback hosts. Redirects are not followed, so the API key is never forwarded
  to another host.
- **Error handling.** Network failures/timeouts raise `ProviderConnectionError`;
  HTTP 401/403 raise `ProviderAuthError`; HTTP 429 raises
  `ProviderRateLimitError` (with parsed `Retry-After`); malformed, empty,
  incomplete, non-streaming JSON error bodies, or non-2xx responses raise
  `ProviderResponseError`. Provider error details are truncated, single-line,
  and redact the API key and bearer tokens. No automatic retries are performed
  in this milestone.
- **Persistence rules.** Conversations are created lazily with the first user
  message (title taken from that message, max 60 characters). The user message
  is saved before calling the provider; the assistant message is saved only
  after a complete, non-empty stream. SQLite uses WAL mode with
  `synchronous=NORMAL` for fast local commits and owner-only file permissions
  on POSIX systems.
- **UI separation.** `LarpyApp` handles rendering, input, and slash commands;
  `ConversationService` is UI-agnostic and fully tested without Textual.
  Untrusted text is stripped of terminal control sequences and bidi overrides,
  Rich markup is disabled for literal text, and assistant Markdown links are
  never opened automatically.
- **Secret isolation in desktop UI.** The API key exists only in `Settings`
  (excluded from `repr`), the provider's HTTP client headers, and environment
  variables. The desktop bridge exposes only non-secret runtime metadata and
  conversation operations to the local frontend; error messages never include
  request headers or the key.
- **Schema migrations.** Databases at schema version 1 are migrated forward to
  version 2 at startup without losing conversations or messages.
- **Secrets.** The API key exists only in `Settings` (excluded from `repr`),
  the provider's HTTP client headers, and environment variables. Error messages
  never include request headers or the key.

## Data and privacy

- Conversations and messages are stored locally in SQLite at `LARPY_DB_PATH`
  (default `~/.larpy/larpy.db`).
- Message text in the active conversation is sent to the configured cloud
  provider to generate replies. Nothing else (files, screen, notes) is read or
  uploaded.
- Do not put secrets in chat messages; they are stored in the local database
  and sent to the configured provider.

## Tests and checks

```bash
pytest
ruff check src tests
ruff format --check src tests
mypy
```

Tests mock all HTTP calls with `httpx.MockTransport` and use in-memory fake
providers for the service and UI; they require no API key or network access.
Desktop tests cover the thread-safe runtime, bridge, preferences, hotkey
parsing, and local asset checks without needing a GUI.

## Current limitations

- **Text-only.** The configured TokenRouter route is text-only. The desktop
  Capture button is a placeholder; OCR and vision are future work.
- **Think mode is capability-gated.** The Think toggle is disabled because no
  currently configured provider/model advertises reasoning support; it is never
  simulated. Attachments are also a placeholder.
- **Desktop shell target.** The native desktop window is primary on Windows
  (WebView2 + RegisterHotKey). WSL/Linux can run the Textual UI with
  `larpy --tui`; desktop launch there requires an installed pywebview GUI backend
  and lacks the Windows-only hotkey behavior.
- **Global hotkey is toggle-only.** Closing the window exits the app; there is
  no system tray or background startup option yet.
- **No tools yet.** No file access, notes, research, shell, or GitHub tools.
- **No context-size management.** Every message in the active conversation is
  sent on each request; very long conversations may exceed the model's context
  window and receive a provider error.
- **No retry/backoff UI.** Rate-limit and transient network errors are shown to
  the user; retrying is manual.
- **Partial replies are not persisted.** Only the user message stays in history
  after a failed or cancelled stream.
- **Model switches are session-only.** `/model <id>` does not edit `.env` or
  persist across restarts.
- **Single local profile.** One SQLite database, no multi-user separation or
  encryption at rest.
- **Live gateway smoke test not yet run.** The test suite is fully mocked.
  Verify the real TokenRouter route with a small prompt after setting
  `LARPY_API_KEY`.
- **Platform verification.** Developed and tested on Linux/WSL with Python
  3.12; code targets Python 3.11+ and uses cross-platform libraries (`pathlib`,
  Textual, SQLite, httpx), but has not yet been exercised on native Windows.


## L.A.R.P.Y. Web + hosted Python API

The GitHub Pages web client lives at `index.html`. It talks to a small FastAPI
service defined in `api/main.py`; the Python service relays OpenAI-compatible
streaming requests to TokenRouter. The browser sends its provider key in
`X-API-Key` for each request. The backend does not persist or log that key.

### Deploy the Python API (Render)

[![Deploy to Render](https://render.com/images/deploy-to-render-button.svg)](https://render.com/deploy?repo=https://github.com/sahandkhodayi/L.A.R.P.Y)

1. Open the Deploy to Render link and authorize Render to access this repository.
2. Review the Blueprint. It creates a free Python web service named `larpy-api`.
3. Deploy it and wait for the service health check at `/api/health` to pass.
4. Copy the service's actual `https://...onrender.com` URL.
5. Open the GitHub Pages website, open Settings, and replace the Python API URL
   with that actual Render URL.
6. Paste your TokenRouter API key and press **Test connection**. The test checks
   backend health and calls TokenRouter's `/v1/models` endpoint to validate the key.
7. Save settings and send a chat message.

The current TokenRouter OpenAI-compatible base URL is
`https://api.tokenrouter.io/v1`. The backend uses that endpoint by default.
Do not paste API keys into GitHub, `render.yaml`, source code, or issue reports.

### API endpoints

- `GET /api/health` — service health.
- `GET /api/models` — validates the supplied key and returns available models.
- `POST /api/test` — sends a tiny real completion to validate the key and selected model.
- `POST /api/chat/completions` — streams chat-completion SSE from TokenRouter.

The Render free web service may spin down after inactivity, so its first request
after a quiet period can take longer while it wakes up. See
[Render's free service behavior](https://render.com/docs/your-first-deploy).
