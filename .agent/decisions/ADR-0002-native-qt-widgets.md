# ADR-0002: Native Qt Widgets desktop companion

- **Status:** Accepted for the current desktop application
- **Date:** 2026-12-25
- **Supersedes:** ADR-0001 as the active product UI decision (ADR-0001 remains as the historical Iced prototype decision).
- **Decision owner:** Product direction requested by the user.

## Context

The Rust/Iced implementation was difficult for the user to build and the tested WSL UI did not meet the intended product experience. The user asked for a compact Windows-style study assistant, a strong Snapshot/image-math workflow, working TokenRouter chat, no voice for now, and a way to run the application without installing Rust/Cargo.

The repository already retained a substantial Python backend: conversation orchestration, SSE provider client, SQLite, Reader, capture/OCR modules, and a thread-safe DesktopRuntime. This allows changing the UI/runtime packaging without replacing these tested core services.

## Decision

Use **PySide6 Essentials (Qt Widgets)** for the primary desktop UI and reuse the existing Python backend in `src/larpy/`.

- No WebView, PyWebView, QtWebEngine, Electron, Tauri, browser frontend or HTML/JS UI in the primary app.
- Original 2026-12-25 UI direction: the first Qt prototype opened on a Reader-first workbench with an orbital-lens mascot and graphite/olive/copper theme.
- Superseding product correction (2026-12-26): open directly into a small chat-first study companion; keep Snapshot and concise study tools one click away; use a black/charcoal palette with restrained violet; remove the orb/mascot and dashboard. This correction changes presentation and navigation, not the native Qt or Python service-layer decisions.
- Reuse `DesktopRuntime`, `ConversationService`, `ReaderService`, provider adapter and SQLite. Network work and blocking Reader operations remain off the Qt GUI thread.
- Voice and microphone functionality are out of scope until the user explicitly requests them.
- Use PyInstaller to produce a Windows portable folder/ZIP that bundles Python and Qt. End users do not need Python, Rust, Cargo or WebView.
- Keep the existing Rust/Iced code as an archived prototype for now; it is not required for current app use.

## Reader/API constraints

The default TokenRouter model route is treated as text-only. Images are captured/imported and previewed locally. Pix2Text is optional CPU OCR; reviewed extracted text/LaTeX is sent only after the user explicitly chooses a Reader action. The base Windows portable artifact does not currently bundle Pix2Text/PyTorch due to the size of that ML dependency stack. For local OCR development, `scripts/install-ocr-cpu.sh` must install PyTorch from the official CPU-only wheel index before Pix2Text is installed; installing the OCR extra first can pull CUDA/NVIDIA wheels from PyPI.

The default provider route remains `https://api.tokenrouter.com/v1` with model `deepseek/deepseek-v4.1-flash-1214-free`. The real API connection must be tested through Settings with the user's key; automated tests mock provider HTTP calls.

## Consequences

- Developers need Python 3.11+ and app dependencies to run from source. This is a developer requirement, not an end-user requirement for the Windows portable package.
- Windows release packaging runs on GitHub Actions / PyInstaller; no Rust toolchain is needed for the current desktop build.
- The current distribution is a portable unsigned ZIP/folder. A signed installer and automatic updater are not implemented.
- Base packaging supports chat, local history, image import/preview/manual text editing and study actions. Automatic local OCR requires the optional Pix2Text extra until a separate OCR bundle is implemented.
- WSLg can display the app but cannot select arbitrary Windows-host application windows; image import is the WSLg route.
