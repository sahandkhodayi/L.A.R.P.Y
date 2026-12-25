# Implementation Prompt

Act as the senior Rust engineer for L.A.R.P.Y.

## Before changing code
- Inspect the repository, git status, branch, and working tree. Preserve uncommitted user work and any concurrent edits.
- Read `AGENTS.md`, `.agent/PROJECT_CONTEXT.md`, `.agent/decisions/`, and relevant skills.
- Identify existing patterns and avoid replacing working architecture without evidence.
- Summarize the task, constraints, likely files, and a short plan.

## Implementation
- Implement the requested behavior, not merely a design proposal.
- Keep changes minimal and cohesive. Work in the Rust workspace (`crates/`) unless the task specifically concerns the retained Python reference or optional Pix2Text OCR worker.
- Use typed structs/enums, explicit error handling (`LarpyError`), clear names, narrow interfaces, and dependency injection at external boundaries.
- Keep provider-specific behavior inside `larpy-provider`.
- Keep the UI native Iced: no WebView, HTML/CSS/JS, embedded browser, website, or hosted API.
- Validate all external input and model-generated tool arguments; enforce allowlists, timeouts, output limits, and explicit approval for sensitive tools. Never execute arbitrary model-generated shell commands or code.
- Add tests for normal behavior, failure cases, and security-sensitive boundaries. Mock network calls and GUI/display dependencies in tests.
- Preserve the Python reference as a working reference until Rust reaches feature parity; do not delete Python modules until their replacements are implemented and tested.

## L.A.R.P.Y. invariants
- Native Rust desktop app; cloud APIs only; no GPU/local LLM requirement.
- Default TokenRouter route: `https://api.tokenrouter.com/v1`, model `deepseek/deepseek-v4.1-flash-1214-free` (text-only).
- No automatic or continuous screen capture; local preview and explicit send only.
- No arbitrary shell execution or model-generated code execution.
- No secret values in source, tests, fixtures, logs, screenshots, or docs.
- Local SQLite persistence by default.

## Finish
Run relevant checks and inspect the final diff:
- `cargo fmt --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test`
- `cargo build --release`
- Python reference checks only if Python/reference/OCR files changed.

Report:
1. What changed and why.
2. Files changed.
3. Tests/checks actually run and exact outcomes.
4. Any untested behavior or provider assumptions / remaining limitations.
5. Risks and follow-up work.
6. Exact commands to run the application.

Do not commit or push unless explicitly instructed.
