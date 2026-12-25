# Skill: Rust Quality

Use this skill for Rust implementation and refactoring in L.A.R.P.Y.

- Follow existing workspace style; run `cargo fmt` before finishing.
- Keep modules small, typed, and separated by responsibility (UI, provider, orchestration, tools, storage, config).
- Prefer explicit error enums (`LarpyError`) and `Result`; avoid `unwrap`/`expect`/panics in runtime paths. Tests may use `expect` with clear intent.
- Use async I/O for network and streaming; support cancellation with `CancellationToken`; never block the UI/event loop or Tokio worker with long synchronous work (`spawn_blocking` for SQLite/CPU-bound work where appropriate).
- Validate all external/model-produced input with typed schemas; enforce allowlists, timeouts, output limits, and approval gates.
- Keep secret values inside `SecretString`/environment/keyring; never include keys or request headers in `Debug`, logs, errors, or UI state.
- Handle platform differences in `larpy-platform`/`larpy-voice` adapters, not throughout core/UI code. Preserve Windows-first behavior and Linux/WSLg compilation.
- Test edge cases: empty input, malformed input, missing config, timeout, cancellation, permission denial, persistence failure, provider error categories.
- Mock network transports and avoid requiring a display, API key, or paid calls in tests.
- Run `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test`, and `cargo build --release` (or clearly state which checks could not be run). Do not claim checks passed unless they were actually run.
