# ADR-001: Native Desktop UI Framework — Iced over Slint

- **Status:** Accepted
- **Date:** 2026-12-24
- **Scope:** Native desktop shell for L.A.R.P.Y. (Windows first-class; Linux/WSLg supported where practical)

## Context

L.A.R.P.Y. is being transformed from a Python/pywebview desktop shell into a
Rust-native desktop application. The UI must be rendered natively, not through
HTML/CSS/JavaScript in a WebView. It must:

- work without a GPU (CPU software rendering path),
- run on Windows as a first-class target and on Linux/WSLg where practical,
- support custom visual components, the original animated L.A.R.P.Y. mascot,
  smooth but restrained animation, reduced-motion support and keyboard use,
- support Chinese/English/Persian text shaping where possible (Persian is a
  voice language requirement),
- be packageable as a normal desktop executable/installer.

The requested framework evaluation compared **Slint** and **Iced**.

## Spike results (executed in this repository's WSLg environment)

Two minimal native window spikes were compiled in `/tmp/opencode` with the
preinstalled Rust 1.98 toolchain.

### Slint (resolved 1.19.1)

- Declarative `.slint` UI, built-in property animations/states, software
  renderer feature, AccessKit accessibility and good desktop ergonomics.
- **Blocked in this environment:** `cargo build` failed in
  `yeslogic-fontconfig-sys-6.0.2/build.rs` because its Linux backend runs
  `pkg-config --libs --cflags fontconfig`, and `pkg-config` / Fontconfig
  development files are not installed (and `sudo` requires a password).
- Licensing is GPLv3/commercial (with Slint's additional royalty-free license
  options); that is a distribution consideration for a project intended to ship
  freely on Windows and Linux.
- No evidence in this environment that its CPU renderer works under WSLg.

### Iced 0.13.1

- Pure Rust, MIT-licensed, Elm-style message/update/view architecture.
- Built successfully with `tiny-skia` software rendering (no GPU) and
  `cosmic-text`/`rustybuzz`/`swash` text shaping (supports complex scripts such
  as Persian given a suitable system font fallback).
- A spike window opened and stayed alive under WSLg (`DISPLAY=:0`,
  `WAYLAND_DISPLAY=wayland-0`) with exit code 124 from `timeout`, i.e. no crash
  or startup error.
- Canvas API supports an original vector mascot drawn with native geometry and
  colours rather than image/SVG/JS assets.
- Weaknesses accepted: Iced 0.13 has no built-in tween/animation API (we drive
  restrained animations from a tick subscription and respect reduced motion),
  and its accessibility integration is less complete than Slint's AccessKit
  story (we provide keyboard shortcuts, visible focus, contrast tokens and a
  reduced-motion mode; screen-reader semantics remain a known limitation).

## Decision

Use **Iced 0.13** with the `tiny-skia` software renderer, `canvas`, `image`,
`tokio` and `fira-sans` features. The native desktop binary lives in
`crates/larpy-app`, the UI in `crates/larpy-ui`. No Tauri, Electron, WebView,
localhost web UI or browser-based frontend is used by the Rust application.

## Consequences

- Windows and WSLg/Linux share one pure-Rust UI stack; no Fontconfig/pkg-config
  system build dependency is required for the software renderer.
- CPU-only rendering works without a GPU; antialiasing is done by tiny-skia.
- Animations (mascot breathing/blink/orbit/voice bars, subtle UI state changes)
  are tick-driven and disabled/frozen by the **Reduced motion** preference.
- If stronger native accessibility semantics become a hard requirement later,
  upgrading Iced once AccessKit support matures, or revisiting Slint when
  Fontconfig development packages are available, remains a contained UI-crate
  change because all core/provider/storage/reader/voice logic is UI-agnostic.
