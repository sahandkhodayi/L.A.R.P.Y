# ADR-0001: Native Rust GUI Toolkit — Iced

- **Status:** Accepted
- **Date:** 2026-12-24
- **Context:** L.A.R.P.Y. is migrating to a native Rust desktop application. The product requires a Windows-first, Linux/WSLg-practical desktop UI with native rendering, no WebView/embedded browser, no HTML/CSS/JavaScript frontend, no hosted website/API architecture, no GPU requirement, polished desktop-companion presentation, and long-term maintainability.

## Options considered

| Toolkit | Strengths | Concerns | Decision |
| --- | --- | --- | --- |
| **Iced 0.13** (`winit` + `tiny-skia` CPU renderer) | Pure Rust; native OS window/input; retained Elm-style state/message architecture; software rendering via `tiny-skia` works without GPU or WebView; native Canvas for the mascot; image/text-editor/rich-text widgets; MIT license; single-binary packaging; good Windows/Linux support | Younger ecosystem than egui; some widgets (Markdown/LaTeX) require native implementation; accessibility support is not as mature as system toolkits | **Chosen** |
| eframe / egui | Fast to build; pure Rust; active ecosystem; flexible immediate-mode widgets | Immediate-mode styling/model less natural for complex desktop workstation state; text editing/Markdown/math still custom; typical backends prefer GPU (`wgpu`/`glow`) and accessibility is limited | Rejected |
| Slint | Declarative UI language; good embedded/desktop targets; native-ish rendering | Extra DSL and runtime surface; licensing/commercial considerations for some usage; less integrated with our Rust-first codebase and async backend | Rejected |
| Dioxus Desktop | Rust UI with familiar component model | Uses system WebView for desktop rendering — directly violates the no-WebView constraint | Rejected |
| GPUI / Floem | High-performance GPU-oriented Rust UI | Heavy GPU demand and/or immature/small ecosystem; not appropriate for a lightweight personal assistant that must run without a capable GPU | Rejected |
| Tauri / Electron / PyWebView | Web ecosystem, HTML/CSS/JS | Explicitly prohibited: WebView/browser frontend, website/hosted architecture | Rejected |

## Decision

Use **Iced 0.13** with `default-features = false` and features:

- `tiny-skia` — CPU software rasterizer (no WebView, no GPU requirement)
- `fira-sans` — bundled readable desktop typography
- `advanced` — native text editor and rich-text text features
- `image` — local image preview in Reader
- `canvas` — native Canvas for the animated L.A.R.P.Y. mascot/character
- `tokio` — async commands integrated with the Iced runtime

The UI lives in `crates/larpy-ui` with native views (Home, Chat, Reader, Settings, modals, file picker), theme tokens, reusable widgets, a native Markdown/LaTeX preview renderer, and a Canvas-drawn companion character. No HTML/CSS/JavaScript, WebView, embedded browser, website, or hosted API is part of this UI.

## Consequences

- The desktop app compiles to a native Rust binary with an OS-native window (`winit`) and renders on CPU via `tiny-skia`, so it works on machines without a capable GPU.
- Windows is the primary target; Linux/WSLg uses the same code with native windowing (display required). Platform-specific capabilities (screen capture, credential store, audio tools) remain behind `larpy-platform`/`larpy-voice` adapters.
- Styling is controlled through explicit Rust design tokens (`theme.rs`) and widget styles; there is no CSS pipeline or web asset bundling.
- Markdown, math preview, and syntax presentation are implemented natively in Rust; they intentionally cover common cases rather than a full browser/TeX engine.
- Accessibility support is more limited than native Win32/UIA toolkits; this is accepted for the initial release and remains a follow-up item if deeper accessibility integration is required.
- Adding another GUI framework later would require an explicit new ADR; no WebView-based toolkit may be substituted.

## Verification notes

- `cargo test -p larpy-ui` covers UI logic (state metadata, markdown parsing/preview, theme/mascot logic, file picking) without requiring a display.
- The crate compiles with the workspace's pinned `iced` features and no WebView dependencies.
