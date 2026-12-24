# L.A.R.P.Y.

A local, terminal-based personal AI system assistant powered by cloud LLM APIs.

This repository contains the terminal chat interface (`larpy --tui`), the
desktop application (`larpy`) built with pywebview/WebView2, the local
**Reader** (capture/import → preview → CPU OCR for text + LaTeX → DeepSeek
study modes → local reading history), and the hosted web client (`index.html`)
plus FastAPI proxy (`api/main.py`).

The default provider route is TokenRouter's OpenAI-compatible
`https://api.tokenrouter.com/v1` with model
`deepseek/deepseek-v4.1-flash-1214-free`. That route is text-only, so the
default Reader workflow is: **image → local OCR → extracted text/LaTeX →
DeepSeek text API**. Images are never sent to the text-only model.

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

### Hosted API (local development)

The web client's FastAPI proxy can also be run locally:

```bash
python -m pip install -r requirements-api.txt
uvicorn api.main:app --port 8000
```

The API tests use mocked provider transports and do not require a key or network
access.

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
| `LARPY_VISION_PROVIDER` / `LARPY_VISION_MODEL` | No | — | Optional, disabled-by-default route for future direct image understanding. Set both only after verifying image input works; the Reader uses local OCR + text API by default. |

## Run

```bash
larpy            # desktop window (Windows); use --tui on WSL/Linux without a webview backend
larpy --tui      # terminal interface (Textual)
```

### Desktop interface

`larpy` launches a resizable dark scientific-workstation window (default
1080×720, minimum 380×460) on Windows using the native pywebview/WebView2 shell:

- **Home command center:** companion identity, connection/system status,
  recent conversations, quick study/capture actions, and a focused command bar.
- **Workspace navigation:** Home, Chat, Reader, Library, and Settings views with
  a responsive sidebar; conversation sidebar with new chat, switch, rename,
  delete, and backend title/message search.
- **Chat workspace:** clean message spacing, collapsible Reader page context
  cards, Markdown with locally bundled syntax highlighting and KaTeX math
  rendering (no CDN or network assets), safe link handling, code-block copy
  buttons, per-message copy actions, timestamps, and restrained animations
  with reduced-motion support.
- Streaming responses with immediate thinking indicator and Stop button.
- Multiline composer: `Enter` sends, `Shift+Enter` inserts a newline, `Esc`
  cancels generation while streaming.
- Model selector (session-only) with provider `/models` discovery, Think toggle
  (disabled unless the active provider/model advertises reasoning support),
  settings workspace with organized Connection / Appearance / Privacy /
  Shortcuts sections, themes, always-on-top toggle, and local storage info.
  The key itself is never shown in the UI and stays in `.env`.
- Connection diagnostics in Settings and Home: **Test connection** sends a tiny
  real completion to the active provider/model and distinguishes backend
  errors, authentication failures, unavailable/invalid models, rate limits,
  timeouts, and successful replies. Health checks alone never show a connected
  state; permission errors, model changes, and failed completions update the
  status instead of showing a fake green indicator.
- Partial replies from failed or cancelled streams stay visible marked
  `partial · not saved` and are never written to SQLite.
- Global show/hide hotkey (`LARPY_HOTKEY`, default `Ctrl+Shift+Space`), native
  window controls (minimize, maximize, close, resize), and remembered window
  geometry/theme in `desktop.json` alongside the database (default
  `~/.larpy/desktop.json`).
- **Library:** saved Reader pages listed with OCR metadata, warnings, search,
  reopen, and safe delete.
- **Reader · Capture & OCR:**
  - Explicit user-triggered region capture, full-screen capture, image-file
    import, clipboard image paste (`Ctrl+V` while Reader is open), and
    drag-and-drop onto the Reader drop zone.
  - Always shows a local image preview first. Nothing is uploaded by capture,
    import, or OCR; sending to the model requires an explicit **Send to model**
    action after reviewing/editing the OCR text.
  - Local CPU OCR with Pix2Text (optional extra) preserves text + LaTeX for
    inline/display formulas, headings/lists, reading order, block confidence,
    and low-confidence warnings. Recommended CPU-only install:
    `pip install torch torchvision --index-url https://download.pytorch.org/whl/cpu`
    then `pip install -e ".[ocr]"` to avoid unnecessary CUDA downloads; no GPU
    or local LLM is required. Recognition does not upload captured images;
    Pix2Text itself may download model weights on first initialization unless
    they are already cached locally.
  - Image preview with zoom controls (50–300%, double-click toggle), OCR busy
    indicator/error states, warnings, and retry flow.
  - Editable extracted Markdown/LaTeX with live local KaTeX preview using the
    existing bundled KaTeX assets. Warnings are visible before sending.
  - Study modes: **Explain**, **Math Tutor**, **Solve**, **Notes**, **Quiz**,
    and **Ask** (question about the page). Prompts frame OCR content as
    untrusted, warn that OCR may contain mistakes, require preserving LaTeX,
    flag uncertain symbols, and forbid inventing missing source content.
  - Extracted pages become conversation context, so follow-up questions work
    without resending the image. The page is linked to its conversation and
    saved with OCR text, LaTeX blocks, warnings, metadata, and optional local
    image in SQLite + the private captures folder.
  - Reading history: reopen saved pages, edit/save OCR text, delete a page and
    its local image safely.
  - Optional text-only provider route stays text-only; separate
    `LARPY_VISION_PROVIDER`/`LARPY_VISION_MODEL` settings exist only for a
    future verified image-input route and are disabled by default.

On WSL/Linux, the desktop shell requires a supported pywebview GUI backend
(GTK WebKit / Qt) and native Windows features (WebView2, global hotkey) are not
available; use `larpy --tui` there.

### Reader (`larpy` desktop)

Press **Reader · Capture & OCR** in the sidebar (or the composer's **Reader** /
**Image** buttons) to open the Reader workflow:

1. Use **Capture region**, **Capture full screen**, **Import image file**, drag
   and drop an image onto the drop zone, or press `Ctrl+V` with an image on the
   clipboard. The image is stored locally in a private temp folder and previewed.
2. Press **Extract text & math** to run local CPU OCR with Pix2Text (requires
   `pip install -e ".[ocr]"`). Text, inline/display LaTeX, reading order,
   headings/lists, confidence warnings, and OCR errors are shown in the Reader.
3. Review/edit the extracted Markdown/LaTeX and check the rendered KaTeX
   preview. Press **Save page locally** to persist the image, OCR text, blocks,
   warnings, and metadata in SQLite + the local captures folder.
4. Choose **Explain**, **Math Tutor**, **Solve**, **Notes**, **Quiz**, or
   **Ask** (enter a question), then press **Send to model**. The OCR content is
   framed as untrusted reference material and sent to the configured DeepSeek
   text model. Follow-up questions in the main chat keep the page as context
   without resending the image.
5. Reopen or delete saved pages from the Reader's saved-page history.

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
  capture/
    ...                  Local screen capture/import adapters + managed files
  extraction/
    models.py            Extraction blocks, warnings, records (typed)
    formatter.py         Reading-order Markdown + LaTeX formatting, warnings
    ocr.py               Lazy CPU Pix2Text engine + OCR orchestration/timeouts
    preview.py           OCR prompt framing, study modes, preview payloads
  reader.py              Reader workflow service over capture + OCR + SQLite
  providers/
    base.py              ChatProvider protocol, capabilities, diagnostics protocol
    openai_compatible.py httpx client, SSE parsing, error mapping, real test/list models
  conversation/
    service.py           Active conversation, context assembly, streaming, diagnostics
  storage/
    base.py              ConversationStore protocol
    sqlite.py            SQLite schema v2, forward migrations, CRUD, search, WAL mode
  ui/
    app.py               Textual app, widgets, commands, streaming worker (--tui)
    commands.py          Slash-command parser (pure)
    text.py              Terminal text sanitization
    viewmodels.py        JSON-serializable DTOs for the desktop UI
    desktop/
      shell.py           pywebview window, hotkey, geometry, dark titlebar
      bridge.py          JS API bridge, event push, preferences, window actions
      controller.py      Thread-safe backend runtime over ConversationService + Reader
      hotkey.py          Windows RegisterHotKey wrapper
      platform_support.py Desktop backend detection and capability reporting
      settings_store.py  Local desktop preferences (JSON, no secrets)
      assets/            Local HTML/CSS/JS + vendored markdown-it, highlight.js, KaTeX
```

Key design decisions:

- **Provider adapter boundary.** `ConversationService` only sees
  `ChatProvider` events (`TextDelta`, `StreamComplete`), diagnostics results, and
  `ProviderError` subclasses. Gateway-specific SSE parsing, error status mapping,
  model discovery, real connection-test completions, and `Retry-After` handling
  live in `OpenAICompatibleProvider`. `ProviderCapabilities` explicitly records
  `supports_vision=False`; a vision-capable provider can be added later without
  touching conversation logic. The UI never sends images.
- **Direct `httpx` instead of an SDK.** Streaming SSE parsing is small and
  explicit, dependency weight stays low, and error mapping/redaction is under
  our control. Remote base URLs must use HTTPS; plain HTTP is accepted only for
  loopback hosts. Redirects are not followed, so the API key is never forwarded
  to another host.
- **Error handling.** Network failures/timeouts raise `ProviderConnectionError`;
  HTTP 401/403 raise `ProviderAuthError`; HTTP 429 raises
  `ProviderRateLimitError` (with parsed `Retry-After`); malformed, empty,
  incomplete, non-streaming JSON error bodies, unexpected redirects, or non-2xx
  responses raise `ProviderResponseError`. Provider error details are truncated,
  single-line, and redact the API key and bearer tokens. No automatic retries
  are performed in this milestone.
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
ruff check src tests api
ruff format --check src tests api
mypy
```

Tests mock all HTTP calls with `httpx.MockTransport` and use in-memory fake
providers for the service and UI; they require no API key or network access.
Desktop tests cover the thread-safe runtime, bridge, preferences, search,
connection diagnostics, model discovery, hotkey parsing, and local asset/DOM-ID
consistency without needing a GUI. Frontend tests additionally run `node --check`
on every desktop JS module and the web client module script. API tests cover
CORS, key handling/redaction, real connection tests, redirects, `Retry-After`,
payload limits, compressed SSE decoding, and stream interruption. CI runs
`pytest`, `ruff check`, `ruff format --check`, and `mypy` on Python 3.11 and 3.12
with Node 20 for frontend syntax checks (`.github/workflows/ci.yml`).

## Current limitations

- **Text-only default model.** The configured TokenRouter route is text-only.
  The Reader therefore uses the local OCR → text/LaTeX → DeepSeek workflow;
  direct image understanding is not enabled unless a separate vision route is
  configured and verified.
- **Think mode is capability-gated.** The Think toggle is disabled because no
  currently configured provider/model advertises reasoning support; it is never
  simulated. Arbitrary non-image attachments are not supported; image handling
  goes through the Reader (local preview + OCR, never raw image upload).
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
- **Platform verification.** Developed and tested primarily on Linux/WSL with
  Python 3.12; code targets Python 3.11+ and uses cross-platform libraries
  (`pathlib`, Textual, SQLite, httpx), but has not yet been exercised on native
  Windows in this environment.
- **OCR extras are optional.** Pix2Text + CPU inference packages are not
  installed by default (they are large). Without `pip install -e ".[ocr]"`, the
  Reader still supports capture/preview/manual editing/saving/chat, but local
  OCR reports an explicit unavailable error. Tests mock the OCR engine. The
  Pix2Text adapter was checked against the Pix2Text 1.1.7 package API
  (`from_config`, `recognize(..., file_type="text_formula", return_text=False)`),
  but real runtime OCR was not executed in this environment: the optional CPU
  dependency installation was blocked by slow/flaky network/SSL downloads even
  after installing CPU-only torch/torchvision; first initialization may also
  download model weights unless cached.
- **Live verification.** On 2026-12-23/24 the TokenRouter endpoint
  (`https://api.tokenrouter.com/v1`) was smoke-tested directly with the local
  `.env` key (key not printed or logged): the real connection test returned
  `L.A.R.P.Y. online` (model `deepseek-v4.1-flash-1214`, ~4.8 s latency), model
  discovery returned 187 models including
  `deepseek/deepseek-v4.1-flash-1214-free`, and a streaming completion finished
  with a `stop` reason. The deployed Render API at
  `https://larpy-api.onrender.com/api/health` timed out from this environment,
  so production deployment still needs an account-side redeploy/verification;
  `https://larpsociety.ir` returned HTTP 200.
- **Web Reader is informational only.** The hosted browser client cannot run
  local OCR or capture the desktop; its Reader modal explains the desktop
  workflow instead of pretending to process images locally.


## L.A.R.P.Y. Web + hosted Python API

The GitHub Pages web client lives at `index.html`. It talks to a small FastAPI
service defined in `api/main.py`; the Python service relays OpenAI-compatible
streaming requests to TokenRouter. The browser sends its provider key in
`X-API-Key` for each request. The backend does not persist or log that key.

The web client uses an SSE-event-aware stream parser (CRLF/multiline/chunk-safe),
shows connection/stream errors in the UI, supports Stop/cancellation through the
proxy, and keeps the key in session storage only with an explicit **Clear saved
key** action. Provider/backend errors are redacted before display, and partial
replies from failed or stopped streams stay visible marked `partial · not saved`
without being written to `localStorage`. CORS allows the configured deployed
origins plus localhost development origins and `Content-Type`/`X-API-Key`
preflight headers.

The web **Test connection** flow checks backend health and then performs a real
minimal completion; only a successful completion shows Connected and saves the
verified base URL/model/key for the tab. **Discover models** only loads the
model list and does not claim a verified connection. The browser Reader modal
is informational: local capture and CPU OCR run only in the desktop app.

### Deploy the Python API (Render)

[![Deploy to Render](https://render.com/images/deploy-to-render-button.svg)](https://render.com/deploy?repo=https://github.com/sahandkhodayi/L.A.R.P.Y)

1. Open the Deploy to Render link and authorize Render to access this repository.
2. Review the Blueprint. It creates a free Python web service named `larpy-api`.
3. Deploy it and wait for the service health check at `/api/health` to pass.
4. Copy the service's actual `https://...onrender.com` URL.
5. Open the GitHub Pages website, open Settings, and replace the Python API URL
   with that actual Render URL.
6. Paste your TokenRouter API key and press **Test connection**. The test checks
   backend health and sends a tiny real completion to TokenRouter with the selected
   model to validate the key and route; success saves the verified settings for
   this browser tab.
7. Send a chat message. You can still edit and **Save settings** manually; a
   changed configuration resets the connection badge to unverified until tested.

The verified TokenRouter OpenAI-compatible base URL for this project is
`https://api.tokenrouter.com/v1`. The backend uses that endpoint by default
(overridable with `PROVIDER_BASE_URL`). `api.tokenrouter.io` expects a different
key format and rejects this project's TokenRouter key.
Do not paste API keys into GitHub, `render.yaml`, source code, or issue reports.

Backend configuration is provider-neutral:

| Variable | Default | Purpose |
| --- | --- | --- |
| `PROVIDER_BASE_URL` | `https://api.tokenrouter.com/v1` | OpenAI-compatible upstream base URL used by the proxy. |
| `DEFAULT_MODEL` | `deepseek/deepseek-v4.1-flash-1214-free` | Default model when `/api/test` or `/api/chat/completions` omits `model`. |
| `PROVIDER_TIMEOUT` | `180` | Upstream read timeout in seconds (5–600). |
| `APP_ORIGIN` | `https://larpsociety.ir` | Extra CORS-allowed origin for deployments. |

The proxy keys are supplied per request in `X-API-Key`, never configured on the
server. The health endpoint reports a label derived from `PROVIDER_BASE_URL`
(`TokenRouter` for TokenRouter hosts, otherwise `OpenAI-compatible`).

### API endpoints

- `GET /api/health` — service health and configured provider label.
- `GET /api/models` — validates the supplied key and returns available models.
- `POST /api/test` — sends a tiny real completion to validate the key and selected model.
- `POST /api/chat/completions` — streams chat-completion SSE from the configured
  provider, forwarding rate-limit headers and rejecting redirects/oversized or
  invalid requests.

The Render free web service may spin down after inactivity, so its first request
after a quiet period can take longer while it wakes up. See
[Render's free service behavior](https://render.com/docs/your-first-deploy).
