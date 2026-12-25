# Skill: Python Quality (Retained Reference / OCR Worker)

Use this skill only when changing the retained Python reference implementation (`src/larpy/`, `tests/`) or the optional Python/Pix2Text OCR worker. The product target is the native Rust application; do not add new product features in Python.

- Follow existing project style; otherwise use PEP 8 and modern typing.
- Prefer small functions and explicit dependencies.
- Use dataclasses or Pydantic models for structured boundaries where appropriate.
- Use pathlib for paths and context managers for resources.
- Use async functions for async I/O; do not block the event loop with synchronous network or long-running work.
- Catch specific exceptions and preserve useful error context.
- Avoid mutable global state.
- Keep configuration centralized and validate it at startup.
- Write tests with pytest; isolate external services and filesystem state with fixtures/temp directories.
- Test edge cases: empty input, malformed input, missing config, permission denial, timeout, cancellation, and persistence failure.
- Do not delete Python modules until their Rust replacements are implemented and tested.
- Run formatting, linting, type checking, and tests if configured. Do not claim checks passed unless they were actually run.
