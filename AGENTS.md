# L.A.R.P.Y. — Instructions for Coding Agents

You are working in the L.A.R.P.Y. repository: a **Windows-first native Rust desktop personal AI assistant** powered by cloud LLM APIs. The product is a desktop application, not a website or terminal UI.

## Product constraints

- **Native Rust desktop application.** The target UI is built with Iced (`iced` with the CPU `tiny-skia` renderer) using native widgets and Canvas drawing. No WebView, embedded browser, HTML/CSS/JavaScript frontend, Electron, Tauri, or PyWebView.
- **No hosted website or web application.** Do not add GitHub Pages frontends, FastAPI/Render backends, browser clients, or hosted API deployment architecture.
- **Cloud inference only.** Use the OpenAI-compatible TokenRouter route by default:
  - Base URL: `https://api.tokenrouter.com/v1`
  - Default model: `deepseek/deepseek-v4.1-flash-1214-free`
  - Keep base URL, model, provider adapter, and credentials configurable. Never assume a provider from a model name.
  - Do not require a local LLM, CUDA, or a capable GPU.
- **Keep TokenRouter working.** The default route is text-only. Direct image understanding is disabled by default and must only be claimed after explicit verification.
- **Local persistence.** Conversations, messages, Reader pages/OCR results, notes, and preferences live in local SQLite and local files unless the user explicitly sends content to the configured cloud provider.
- **Privacy-first screen capture.** Capture is explicit, one-shot, user-initiated; show a local preview and require an explicit send action before any content leaves the machine. Never capture continuously or in the background.
- **Tools and permissions.** The model may request tools; application code validates arguments with typed schemas, checks an allowlist, enforces timeouts and output limits, and requires explicit approval for sensitive/side-effecting actions. Never execute arbitrary model-generated shell commands or code.
- **Voice is optional and explicit.** No always-on microphone. Voice input requires consent, records only while push-to-talk is active, and keeps audio local; only the transcript may be sent through the chat provider.
- **Secrets stay out of source and display.** API keys come from `LARPY_API_KEY`/`.env` or the OS credential manager. Never log, print, commit, or show API keys.
- **Preserve the Python reference for now.** `src/larpy/` and `tests/` are retained as a working feature reference until Rust parity is proven. The optional local CPU Pix2Text OCR worker intentionally stays Python behind the Rust `OcrEngine` boundary. Do not delete Python modules until their replacements are implemented and tested. Do not add new product features in Python; the Rust application is the target. Existing `index.html`, `api/`, and `render.yaml` are legacy reference artifacts only and must not be extended or treated as the product architecture.

## Working protocol

1. Inspect the repository, current branch, working tree, existing conventions, and tests before editing. Preserve uncommitted user work.
2. Read `.agent/PROJECT_CONTEXT.md`, the architecture records in `.agent/decisions/`, and the relevant skill files.
3. State a concise plan for non-trivial work, then implement it; do not stop at planning.
4. Prefer small, typed, testable Rust modules and explicit interfaces. Keep UI, provider adapters, streaming, agent orchestration, tools/permissions, persistence, and configuration separated.
5. Add or update tests for behavior changes. Mock external APIs and provider transports; tests must not require paid API calls, network access, or a GUI display.
6. Run the available checks before claiming success: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test`, and `cargo build --release`.
7. Review your own diff for security, regressions, accidental scope expansion, and secrets.
8. Report changed files, exact commands run, actual results, limitations, and follow-up work. At each milestone report what changed, files changed, tests actually executed, results, remaining limitations, and exact commands to run the application.

## Engineering rules

- Rust 2021 edition (workspace `rust-version = "1.80"` or current toolchain compatible).
- Prefer ownership, explicit error types (`LarpyError`), typed schemas (`serde`/explicit validation), and `Result` over panics in runtime code.
- Use async I/O for network calls, streaming, and cancellation where practical (`tokio`, `tokio-util::sync::CancellationToken`).
- Handle provider-specific incompatibilities in provider adapters (`larpy-provider`), not throughout the application.
- Use `tiny-skia`/CPU rendering so the desktop UI works without a GPU or WebView.
- Do not add a framework or dependency without explaining why it is needed.
- Keep the Python reference runnable when touching Python; do not delete Python modules or legacy behavior without verified Rust replacements.

## Repo layout at a glance

- `crates/larpy-core` — domain models, config, state, conversation orchestration, provider/store traits, tools/permissions, agent orchestration.
- `crates/larpy-provider` — OpenAI-compatible/TokenRouter adapter, SSE parsing, redaction, diagnostics.
- `crates/larpy-storage` — SQLite schema/migrations and store implementation.
- `crates/larpy-reader` — local capture/import, optional Python Pix2Text OCR worker, math formatting, Reader workflow.
- `crates/larpy-platform` — OS credential store, screen capture, platform info, external URL validation.
- `crates/larpy-voice` — optional push-to-talk voice adapters and consent-gated service.
- `crates/larpy-ui` — native Iced desktop UI: app state, backend worker bridge, views, mascot, theme, Markdown renderer.
- `crates/larpy-app` — `larpy` desktop binary and diagnostics CLI.
- `src/larpy`, `tests`, `pyproject.toml`, `.env.example` — retained Python reference and optional OCR worker setup.

## Git and user data

- Never overwrite uncommitted user changes.
- Never commit or push unless explicitly authorized.
- Never run destructive Git commands or force-push.
- Never read unrelated personal files.
- Never upload files, screen contents, repository contents, or notes without a task-specific user request and required confirmation.
